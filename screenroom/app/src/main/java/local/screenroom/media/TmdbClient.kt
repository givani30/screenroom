package local.screenroom

import android.content.Context
import android.net.Uri
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.IOException
import java.text.Normalizer
import java.util.Locale

data class CatalogEntry(
    val type: String,
    val id: Int,
    val title: String,
    val overview: String?,
    val backdropPath: String?,
    val posterPath: String?,
    val rating: Double?,
    val releaseYear: Int?
) {
    val backdrop get() = backdropPath?.let { "https://image.tmdb.org/t/p/w1280$it" }
    val poster get() = posterPath?.let { "https://image.tmdb.org/t/p/w500$it" }
    val tileArtwork get() = backdropPath?.let { "https://image.tmdb.org/t/p/w780$it" }
        ?: posterPath?.let { "https://image.tmdb.org/t/p/w342$it" }

    fun toCard() = MediaCard("tmdb:$type:$id", "", "TMDB", title, tileArtwork, overview, null,
        heroArtwork = listOfNotNull(backdrop), catalog = this)
}

internal data class CatalogDetailsData(
    val runtimeMinutes: Int?,
    val lastEpisodeRuntime: Boolean,
    val genres: List<String>,
    val imdbId: String?
)

class TmdbClient(context: Context) {
    private val cache = context.getSharedPreferences("tmdb-matches-v1", Context.MODE_PRIVATE)
    private val token = BuildConfig.TMDB_ACCESS_TOKEN
    private val headers = mapOf("Authorization" to "Bearer $token", "Accept" to "application/json")

    suspend fun match(card: MediaCard, allowNetwork: Boolean = true): CatalogEntry? {
        if (token.isBlank()) return null
        val title = normalize(card.artworkTitle)
        val type = card.catalogType
        val language = Locale.getDefault().toLanguageTag()
        val key = JSONArray(listOf(title, type, card.releaseYear, card.tmdbId, card.imdbId, language)).toString()
        val cached = withContext(Dispatchers.IO) {
            cache.getString(key, null)?.let { stored ->
                try {
                    JSONObject(stored).takeIf { it.optLong("until") > System.currentTimeMillis() }
                } catch (_: JSONException) {
                    null
                }
            }
        }
        if (cached != null) return cached.optJSONObject("entry")?.let { parse(it, it.optString("media_type")) }
        if (!allowNetwork || title.isEmpty()) return null

        return catalogRequest {
            val candidates = when {
                card.tmdbId != null && type != null -> {
                    val item = try {
                        get("/$type/${card.tmdbId}?language=${Uri.encode(language)}")
                    } catch (error: HttpStatus) {
                        if (error.code != 404) throw error
                        null
                    }
                    listOfNotNull(item?.let { type to it })
                }
                card.imdbId != null -> {
                    val response = get("/find/${card.imdbId}?external_source=imdb_id&language=${Uri.encode(language)}")
                    listOf("movie", "tv").filter { type == null || it == type }.flatMap { kind ->
                        response.optJSONArray("${kind}_results").objects().map { kind to it }
                    }
                }
                else -> {
                    val query = Uri.encode(card.artworkTitle)
                    val response = get("/search/${type ?: "multi"}?include_adult=false&language=${Uri.encode(language)}&query=$query")
                    response.getJSONArray("results").objects().mapNotNull { item ->
                        val kind = type ?: item.optString("media_type")
                        val name = if (kind == "tv") "name" else "title"
                        val date = if (kind == "tv") "first_air_date" else "release_date"
                        val year = item.optString(date).take(4).toIntOrNull()
                        val sameTitle = listOf(name, "original_$name").any { normalize(item.optString(it)) == title }
                        if (sameTitle && (card.releaseYear == null || year == card.releaseYear)) kind to item else null
                    }
                }
            }
            val match = candidates.mapNotNull { (kind, item) -> parse(item, kind)?.let { it to item } }
                .distinctBy { (entry, _) -> entry.type to entry.id }.singleOrNull()
            withContext(Dispatchers.IO) {
                save(key, match?.let { (entry, item) -> item.put("media_type", entry.type) })
            }
            match?.first
        }
    }

    private val trendingCache = context.getSharedPreferences("tmdb-trending-v1", Context.MODE_PRIVATE)
    private val movieShelfLifetime = 48 * 60 * 60_000L
    private val positiveLifetime = 6 * 60 * 60_000L
    private val negativeLifetime = 30 * 60_000L

    private data class Availability(val available: Boolean, val checkedAt: Long) {
        // A missing result from the network leaves the last verified outcome intact.
        fun isFresh(now: Long, lifetime: Long) = now - checkedAt in 0 until lifetime
    }

    private fun movieCache() = runCatching {
        JSONObject(trendingCache.getString("movies", "{}").orEmpty())
    }.getOrElse { JSONObject() }

    internal suspend fun cachedTrendingMovies(): List<MediaCard> = withContext(Dispatchers.IO) {
        val now = System.currentTimeMillis()
        val cached = movieCache()
        if (cached.optString("language") != Locale.getDefault().toLanguageTag()) return@withContext emptyList()
        cached.optJSONArray("shelf").objects().mapNotNull { item ->
            val age = now - item.optLong("checkedAt")
            if (age !in 0 until movieShelfLifetime) return@mapNotNull null
            item.optJSONObject("entry")?.let { parse(it, "movie") }?.toCard()
        }
    }

    suspend fun trending(type: String, force: Boolean = false): List<MediaCard>? {
        if (token.isBlank()) return null
        val language = Locale.getDefault().toLanguageTag()
        return catalogRequest {
            val entries = get("/trending/$type/week?language=${Uri.encode(language)}")
                .getJSONArray("results").objects().mapNotNull { item ->
                    parse(item, type)?.let { it to item }
                }.distinctBy { it.first.id }.take(20)
            if (type == "movie") digitallyAvailableMovies(entries, language, force)
            else entries.map { it.first.toCard() }
        }
    }

    private suspend fun digitallyAvailableMovies(
        entries: List<Pair<CatalogEntry, JSONObject>>, language: String, force: Boolean
    ): List<MediaCard> = withContext(Dispatchers.IO) {
        val outcomes = mutableMapOf<Int, Availability>()
        movieCache().optJSONArray("outcomes").objects().forEach { item ->
            val id = item.optInt("id")
            if (id > 0) outcomes[id] = Availability(item.optBoolean("available"), item.optLong("checkedAt"))
        }
        val now = System.currentTimeMillis()
        val requests = Semaphore(5)
        val checked = entries.map { (entry, _) ->
            async {
                val cached = outcomes[entry.id]
                val lifetime = if (cached?.available == true) positiveLifetime else negativeLifetime
                if (!force && cached?.isFresh(now, lifetime) == true) return@async entry.id to cached
                val result = requests.withPermit {
                    catalogRequest {
                        val markets = get("/movie/${entry.id}/watch/providers").getJSONObject("results")
                        markets.keys().asSequence().any { market ->
                            val providers = markets.optJSONObject(market)
                            digitalOfferTypes.any { type -> (providers?.optJSONArray(type)?.length() ?: 0) > 0 }
                        }
                    }
                }
                entry.id to (result?.let { Availability(it, System.currentTimeMillis()) } ?: cached)
            }
        }.awaitAll()
        checked.forEach { (id, value) -> if (value != null) outcomes[id] = value }
        val eligible = entries.mapNotNull { (entry, item) ->
            val result = outcomes[entry.id]?.takeIf {
                it.available && it.isFresh(System.currentTimeMillis(), movieShelfLifetime)
            } ?: return@mapNotNull null
            entry to JSONObject().put("entry", item).put("checkedAt", result.checkedAt)
        }
        val retained = outcomes.entries.sortedByDescending { it.value.checkedAt }.take(100).map { (id, value) ->
            JSONObject().put("id", id).put("available", value.available).put("checkedAt", value.checkedAt)
        }
        val snapshot = JSONObject().put("language", language)
            .put("outcomes", JSONArray(retained)).put("shelf", JSONArray(eligible.map { it.second }))
        ensureActive()
        trendingCache.edit().putString("movies", snapshot.toString()).apply()
        eligible.map { it.first.toCard() }
    }

    private val digitalOfferTypes = listOf("flatrate", "free", "ads", "rent", "buy")

    internal suspend fun details(entry: CatalogEntry): CatalogDetailsData? = catalogRequest {
        val language = Uri.encode(Locale.getDefault().toLanguageTag())
        val item = get("/${entry.type}/${entry.id}?language=$language&append_to_response=external_ids")
        val runtime = if (entry.type == "movie") {
            item.optInt("runtime").takeIf { it > 0 }
        } else {
            val runtimes = item.optJSONArray("episode_run_time")
            (0 until (runtimes?.length() ?: 0))
                .mapNotNull { runtimes?.optInt(it)?.takeIf { minutes -> minutes > 0 } }
                .firstOrNull()
        }
        val lastEpisodeRuntime = if (entry.type == "tv" && runtime == null) {
            item.optJSONObject("last_episode_to_air")?.optInt("runtime")?.takeIf { it > 0 }
        } else null
        CatalogDetailsData(
            runtimeMinutes = runtime ?: lastEpisodeRuntime,
            lastEpisodeRuntime = lastEpisodeRuntime != null,
            genres = item.optJSONArray("genres").objects().mapNotNull {
                it.optString("name").takeIf(String::isNotBlank)
            },
            imdbId = listOfNotNull(
                item.optJSONObject("external_ids")?.optString("imdb_id"),
                item.optString("imdb_id")
            ).firstOrNull { it.matches(Regex("tt[0-9]+")) }
        )
    }

    private suspend fun get(path: String) =
        JSONObject(request("https://api.themoviedb.org/3$path", headers, catalog = true))

    private suspend fun <T> catalogRequest(load: suspend () -> T): T? = try {
        load()
    } catch (_: IOException) {
        null
    } catch (_: JSONException) {
        null
    }

    private fun save(key: String, entry: JSONObject?) = synchronized(cache) {
        val now = System.currentTimeMillis()
        val ttl = if (entry == null) 6 * 60 * 60 * 1000L else 30 * 24 * 60 * 60 * 1000L
        val editor = cache.edit()
        val live = cache.all.mapNotNull { (savedKey, stored) ->
            if (savedKey == key) return@mapNotNull null
            val until = runCatching { JSONObject(stored as String).getLong("until") }.getOrDefault(0)
            if (until <= now) {
                editor.remove(savedKey)
                null
            } else savedKey to until
        }
        live.sortedByDescending { it.second }.drop(255).forEach { (oldKey, _) -> editor.remove(oldKey) }
        editor.putString(key, JSONObject().put("until", now + ttl).put("entry", entry).toString()).apply()
    }

    private fun parse(item: JSONObject, type: String): CatalogEntry? {
        if (type !in listOf("movie", "tv") || item.optBoolean("adult")) return null
        val id = item.optInt("id").takeIf { it > 0 } ?: return null
        val title = item.optString(if (type == "tv") "name" else "title").takeIf { it.isNotBlank() } ?: return null
        return CatalogEntry(type, id, title, item.optString("overview").takeIf { it.isNotBlank() },
            item.optString("backdrop_path").takeIf(imagePath::matches),
            item.optString("poster_path").takeIf(imagePath::matches),
            item.optDouble("vote_average").takeIf { it in 0.0..10.0 && item.optInt("vote_count") > 0 },
            item.optString(if (type == "tv") "first_air_date" else "release_date").take(4).toIntOrNull())
    }

    private fun normalize(title: String) = Normalizer.normalize(title, Normalizer.Form.NFKC)
        .lowercase(Locale.ROOT).filter(Char::isLetterOrDigit)

    private fun JSONArray?.objects() = if (this == null) emptyList() else (0 until length()).mapNotNull(::optJSONObject)

    private val imagePath = Regex("/[a-zA-Z0-9]+\\.(jpg|png)")
}
