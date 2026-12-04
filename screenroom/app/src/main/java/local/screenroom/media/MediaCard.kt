package local.screenroom

import android.content.Intent
import android.net.Uri

data class MediaCard(val id: String, val packageId: String, val source: String, val title: String,
    val artwork: String?, val description: String?, val link: String?, val played: Long? = null,
    val progress: Float? = null, val heroArtwork: List<String> = emptyList(), val artworkTitle: String = title,
    val catalogType: String? = null, val releaseYear: Int? = null, val tmdbId: Int? = null,
    val imdbId: String? = null, val catalog: CatalogEntry? = null) {
    fun launchIntent(): Intent? = runCatching {
        val uri = requireNotNull(link)
        val target = if (uri.contains("#Intent;")) Intent.parseUri(uri, Intent.URI_INTENT_SCHEME)
            else Intent(Intent.ACTION_VIEW, Uri.parse(uri))
        require(target.component == null || target.component?.packageName == packageId)
        require(target.data?.scheme !in listOf("file", "content", "javascript"))
        target.selector = null
        target.setPackage(packageId)
    }.getOrNull()
}

internal fun MediaCard.usesCatalogArtwork() =
    played != null || source.endsWith("Continue Watching")
