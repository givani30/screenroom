package local.screenroom

import android.app.role.RoleManager
import android.content.ComponentName
import android.content.Intent
import android.content.res.Configuration
import android.graphics.drawable.Drawable
import android.util.LruCache
import android.os.Bundle
import android.provider.Settings
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.lifecycleScope
import androidx.compose.foundation.*
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.gestures.BringIntoViewSpec
import androidx.compose.foundation.gestures.LocalBringIntoViewSpec
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.input.key.*
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.*
import androidx.tv.material3.*
import coil.compose.AsyncImage
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.coroutines.launch
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

data class TvApp(val id: String, val label: String, val intent: Intent, val lastUpdate: Long)
class HomeActivity : MainActivity()

@OptIn(ExperimentalTvMaterial3Api::class, ExperimentalFoundationApi::class)
open class MainActivity : ComponentActivity() {
    private val store by lazy { getSharedPreferences("screenroom", MODE_PRIVATE) }
    private val feeds by lazy { MediaRepository(this) }
    private val backdropRenderer by lazy { BackdropRenderer(this) }
    private data class ArtworkKey(val packageId: String, val component: ComponentName?,
        val lastUpdate: Long, val configuration: Configuration)
    private data class AppArtwork(val banner: Drawable?, val icon: Drawable?)
    private val appArtwork = LruCache<ArtworkKey, AppArtwork>(48)
    private val artworkLoads = mutableMapOf<ArtworkKey, Deferred<AppArtwork>>()
    private val defaults = listOf("org.smarttube.stable","com.netflix.ninja","com.crunchyroll.crunchyroid","org.jellyfin.androidtv","com.stremio.one","com.amazon.amazonvideo.livingroom")
    private var apps by mutableStateOf(emptyList<TvApp>())
    private var appRefresh: Job? = null
    private var homePress by mutableIntStateOf(0)
    private var foreground by mutableIntStateOf(0)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            val base = remember { Typography() }
            val systemDensity = LocalDensity.current
            var compactUi by remember { mutableStateOf(store.getBoolean("compactUi", false)) }
            BoxWithConstraints(Modifier.fillMaxSize()) {
                // Keep TV proportions when the system density is unusually high.
                val standardDensity = minOf(systemDensity.density, constraints.maxWidth / 960f)
                val launcherDensity = Density(
                    density = standardDensity * if (compactUi) .9f else 1f,
                    fontScale = systemDensity.fontScale
                )
                CompositionLocalProvider(LocalDensity provides launcherDensity) {
                    MaterialTheme(typography = base.copy(
                        bodyLarge = base.bodyLarge.copy(fontFamily = interfaceFont),
                        bodyMedium = base.bodyMedium.copy(fontFamily = interfaceFont),
                        labelLarge = base.labelLarge.copy(fontFamily = interfaceFont)
                    )) {
                        Screen(compactUi) {
                            compactUi = !compactUi
                            store.edit().putBoolean("compactUi", compactUi).apply()
                        }
                    }
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        appRefresh?.cancel()
        appRefresh = lifecycleScope.launch {
            val installed = withContext(Dispatchers.IO) {
                val query = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LEANBACK_LAUNCHER)
                packageManager.queryIntentActivities(query, 0).mapNotNull {
                    val id = it.activityInfo.packageName
                    if (id == packageName) null else TvApp(id, it.loadLabel(packageManager).toString(),
                        Intent(query).setClassName(id, it.activityInfo.name),
                        runCatching { packageManager.getPackageInfo(id, 0).lastUpdateTime }.getOrDefault(0))
                }.distinctBy { it.id }.sortedBy { it.label.lowercase() }
            }
            if (installed.size != apps.size || installed.zip(apps).any { (new, old) ->
                new.id != old.id || new.label != old.label || new.lastUpdate != old.lastUpdate ||
                    !new.intent.filterEquals(old.intent)
            }) apps = installed
        }
        foreground++
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        homePress++
    }

    private fun open(intent: Intent): Boolean = runCatching { startActivity(intent) }.isSuccess

    private fun openInAppTask(intent: Intent, launcherEntry: Boolean = false): Boolean {
        val launch = Intent(intent).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (launcherEntry) launch.addFlags(Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED)
        return open(launch)
    }
    private fun notice(message: String) = Toast.makeText(this, message, Toast.LENGTH_SHORT).show()

    @Composable
    private fun Screen(compactUi: Boolean, toggleUiScale: () -> Unit) {
        var pins by remember { mutableStateOf(store.getString("pins", null)?.split(',') ?: defaults) }
        var favoritesEditorParent by remember { mutableStateOf("Settings") }
        var panel by remember { mutableStateOf("") }
        var appOptionsParent by remember { mutableStateOf("") }
        var drawerApp by remember { mutableStateOf<String?>(null) }
        var selected by remember { mutableStateOf<TvApp?>(null) }
        var moving by remember { mutableStateOf<List<String>?>(null) }
        val movieRow = "Trending Movies"
        val tvRow = "Trending TV"
        val watchRow = "Continue Watching"
        val stremioRow = "Stremio · Continue Watching"
        val recommendations = "Recommendations"
        val defaultDiscoveryRows = remember {
            if (BuildConfig.TMDB_ACCESS_TOKEN.isNotBlank()) listOf(movieRow, recommendations, tvRow)
            else listOf(recommendations)
        }
        var discoveryOrder by remember {
            val saved = store.getString("discoveryRowOrder", null).orEmpty().split('|')
            mutableStateOf((saved.filter { it in defaultDiscoveryRows } + defaultDiscoveryRows).distinct())
        }
        var hiddenRows by remember {
            mutableStateOf(store.getStringSet("hiddenRows", emptySet()).orEmpty())
        }
        var clock24 by remember { mutableStateOf(store.getBoolean("clock24", true)) }
        var glow by remember { mutableStateOf(store.getBoolean("glow", true)) }
        var manual by remember { mutableIntStateOf(0) }
        val listingsPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
            if (allowed) manual++
        }
        val publisherCards by feeds.cards.collectAsState()
        val trending by feeds.trending.collectAsState()
        val cards = remember(publisherCards, trending) { publisherCards + trending.values.flatten() }
        var details by remember { mutableStateOf<CatalogEntry?>(null) }
        val status by feeds.status.collectAsState()
        val first = remember { FocusRequester() }
        val homeControlFocus = remember { mutableMapOf<String, FocusRequester>() }
        val modalFirst = remember { FocusRequester() }
        var origin by remember { mutableStateOf<FocusRequester?>(null) }
        val scroll = rememberLazyListState()
        var shelfReset by remember { mutableIntStateOf(0) }
        val drawerScroll = rememberLazyGridState()
        val scope = rememberCoroutineScope()
        val horizontalFocus = LocalBringIntoViewSpec.current
        val shelfInset = with(LocalDensity.current) { 38.dp.toPx() }
        val shelfFocus = remember(shelfInset) {
            object : BringIntoViewSpec {
                override fun calculateScrollDistance(offset: Float, size: Float, containerSize: Float): Float =
                    offset - shelfInset.coerceAtMost((containerSize - size).coerceAtLeast(0f))
            }
        }
        val previewTarget = remember { mutableStateOf<String?>(null) }
        val favorites = pins.mapNotNull { id -> apps.find { it.id == id } }
        val watchRows = remember(publisherCards, hiddenRows) {
            if (watchRow in hiddenRows) emptyList() else listOf(
                stremioRow to publisherCards.filter { it.played == null && it.packageId == "com.stremio.one" },
                watchRow to publisherCards.filter { it.played != null }
            ).filter { (_, items) -> items.isNotEmpty() }
        }
        val topWatchRow = watchRows.firstOrNull()
        val topShelfScroll = key(topWatchRow?.first, shelfReset) { rememberLazyListState() }
        val favoritesIndex = watchRows.size
        val recommended = remember(cards) {
            cards.filter { it.played == null && it.source == "SmartTube · Recommended" }
        }
        val config = LocalConfiguration.current
        val aspect = config.screenWidthDp.toFloat() / config.screenHeightDp.coerceAtLeast(1)
        val backdropHeight = if (glow) immersiveBackdropHeight else reducedBackdropHeight
        val bg = canvasColor
        val cardsById = remember(cards) { cards.associateBy { it.id } }
        val selectedCard = cardsById[previewTarget.value]
        val scene = remember(selectedCard, glow, aspect, panel) { mutableStateOf(HeroScene()) }
        val selectedApp = if (selectedCard == null) {
            favorites.firstOrNull { it.id == previewTarget.value } ?: favorites.firstOrNull()
        } else null
        val previewTitle = selectedApp?.label ?: selectedCard?.title
        var heroArtwork by remember { mutableStateOf<ImageBitmap?>(null) }
        val matches = remember(publisherCards) { mutableStateMapOf<MediaCard, CatalogEntry>() }
        LaunchedEffect(selectedApp, panel) {
            if (panel.isEmpty() && selectedApp != null) heroArtwork = null
        }
        LaunchedEffect(selectedCard, glow, aspect, panel) {
            if (panel.isNotEmpty() || selectedCard == null) return@LaunchedEffect
            delay(150)
            val loaded = backdropRenderer.loadHero(selectedCard, glow, aspect, bg)
            scene.value = loaded
            loaded.backdrop?.let { heroArtwork = it }
        }
        if (BuildConfig.TMDB_ACCESS_TOKEN.isNotEmpty()) {
            LaunchedEffect(selectedCard, matches, panel) {
                val card = selectedCard
                if (panel.isNotEmpty() || card == null || !card.usesCatalogArtwork() || matches[card] != null) {
                    return@LaunchedEffect
                }
                delay(200)
                feeds.tmdb.match(card)?.let { matches[card] = it }
            }
            val catalogArtwork = selectedCard?.let { card ->
                matches[card]?.backdrop?.takeIf { scene.value.card == card && scene.value.needsCatalogBackdrop }
            }
            LaunchedEffect(selectedCard, catalogArtwork, glow, aspect, panel) {
                if (panel.isNotEmpty() || selectedCard == null || catalogArtwork == null) return@LaunchedEffect
                backdropRenderer.loadHero(selectedCard, glow, aspect, bg, catalogArtwork)
                    .backdrop?.let { heroArtwork = it }
            }
        }
        val cream = secondaryText
        var clock by remember { mutableStateOf("") }
        val pinnedOrder = moving ?: pins

        fun setPins(value: List<String>) {
            pins = value
            store.edit().putString("pins", value.joinToString(",")).apply()
        }

        fun launch(id: String, card: MediaCard? = null) {
            val app = apps.find { it.id == id }
            if (card?.link != null) {
                if (card.launchIntent()?.let { openInAppTask(it) } == true) return
                if (app != null) {
                    panel = "Open app"
                    selected = app
                    return
                }
            } else if (app != null && openInAppTask(app.intent, launcherEntry = true)) return
            notice("App unavailable")
        }

        fun closePanel() {
            moving = null
            panel = when (panel) {
                "Home rows", "Sources", "Credits", "Home button" -> "Settings"
                "Edit favorites" -> favoritesEditorParent
                "Move favorite" -> "App options"
                "App options" -> appOptionsParent
                else -> ""
            }
        }

        suspend fun focusFavorites() {
            scroll.scrollToItem(favoritesIndex)
            withFrameNanos {}
            runCatching { first.requestFocus() }
        }

        suspend fun focusTopShelf() {
            scroll.scrollToItem(0)
            if (topWatchRow != null || favorites.isNotEmpty()) topShelfScroll.scrollToItem(0)
            val target = topWatchRow?.second?.first()?.let { card ->
                homeControlFocus.getOrPut(card.id) { FocusRequester() }
            } ?: first
            withFrameNanos {}
            runCatching { target.requestFocus() }
        }

        fun finishFavoriteEdit() {
            moving = null
            panel = appOptionsParent
            if (panel.isEmpty()) {
                scope.launch { focusFavorites() }
            }
        }

        LaunchedEffect(foreground, manual) { feeds.refresh(manual > 0 && feeds.manualRequest != manual); feeds.manualRequest = manual }
        LaunchedEffect(foreground, manual) {
            if (BuildConfig.TMDB_ACCESS_TOKEN.isNotBlank()) feeds.refreshTrending(manual > 0)
        }
        LaunchedEffect(clock24) {
            while (true) {
                clock = SimpleDateFormat(if (clock24) "HH:mm" else "h:mm a", Locale.getDefault()).format(Date())
                delay(15_000)
            }
        }
        LaunchedEffect(favorites.firstOrNull()?.id) {
            if (panel.isEmpty() && origin == null && cardsById[previewTarget.value] == null) {
                focusFavorites()
            }
        }
        LaunchedEffect(homePress) {
            if (homePress == 0) return@LaunchedEffect
            panel = ""
            moving = null
            origin = null
            previewTarget.value = null
            shelfReset++
            focusFavorites()
        }
        LaunchedEffect(panel) {
            withFrameNanos {}
            when (panel) {
                "All apps" -> {
                    val target = drawerApp ?: apps.firstOrNull()?.id
                    val requester = target?.let { homeControlFocus["drawer:$it"] }
                    if (runCatching { requester?.requestFocus() }.getOrNull() != true) {
                        runCatching { modalFirst.requestFocus() }
                    }
                }
                "" -> {
                    if (runCatching { origin?.requestFocus() }.getOrNull() != true) {
                        focusFavorites()
                    }
                }
                else -> runCatching { modalFirst.requestFocus() }
            }
        }

        BackHandler(panel.isNotEmpty() || scroll.firstVisibleItemIndex != favoritesIndex ||
            scroll.firstVisibleItemScrollOffset > 0) {
            if (panel.isNotEmpty()) closePanel()
            else scope.launch {
                previewTarget.value = null
                shelfReset++
                focusFavorites()
            }
        }
        Box(Modifier.fillMaxSize().background(bg)) {
            if (panel.isEmpty()) {
                HeroBackdrop(heroArtwork, if (previewTitle == null) .38f else backdropHeight, bg, Modifier.matchParentSize())
                Column(Modifier.fillMaxSize()) {
                    BoxWithConstraints(Modifier.fillMaxWidth().weight(if (previewTitle == null) .27f else .43f)) {
                        val compactHero = maxHeight < 235.dp
                        val tightHero = maxHeight < 150.dp
                        Box(Modifier.fillMaxSize()) {
                            Column(Modifier.fillMaxSize().padding(start = shelfGutter, end = shelfGutter, top = 12.dp, bottom = if (tightHero) 8.dp else 19.dp)) {
                                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                    Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                                        Text("Screenroom", color = primaryText, fontSize = 22.sp,
                                            fontWeight = FontWeight.Bold, letterSpacing = (-.65).sp)
                                        Text(".", color = cream, fontSize = 22.sp, fontWeight = FontWeight.Bold)
                                    }
                                    Row(Modifier.background(Color(0x99141923), RoundedCornerShape(50))
                                        .padding(4.dp),
                                        horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                        val all = homeControlFocus.getOrPut("all") { FocusRequester() }
                                        val focusShelf: () -> Unit = { scope.launch { focusTopShelf() } }
                                        ToolbarButton("All apps", all, focusShelf) { origin = all; panel = "All apps" }
                                        val settings = homeControlFocus.getOrPut("settings") { FocusRequester() }
                                        ToolbarButton("Settings", settings, focusShelf) { origin = settings; panel = "Settings" }
                                    }
                                    Text(clock, Modifier.padding(start = 9.dp), color = Color(0xfff0e9de), fontSize = 14.sp, fontWeight = FontWeight.Medium)
                                }
                                Spacer(Modifier.weight(1f))
                                Crossfade(previewTitle, animationSpec = tween(focusDuration), label = "Preview text") { title ->
                                    HeroCopy(title, compactHero, tightHero)
                                }
                            }
                        }
                    }

                    CompositionLocalProvider(LocalBringIntoViewSpec provides shelfFocus) {
                    LazyColumn(
                        Modifier.fillMaxWidth().weight(if (previewTitle == null) .73f else .57f).drawWithContent {
                            drawContent()
                            if (!glow && scroll.canScrollBackward) {
                                drawRect(Brush.verticalGradient(
                                    colors = listOf(bg.copy(alpha = .72f), Color.Transparent),
                                    endY = 15.dp.toPx()
                                ), size = Size(size.width, 15.dp.toPx()))
                            }
                        },
                        state = scroll,
                        contentPadding = PaddingValues(bottom = 20.dp)
                    ) {
                    fun appRow(title: String, values: List<TvApp>, initial: Boolean = false) {
                        if (values.isEmpty()) return
                        item(title) {
                            Rail(title, horizontalFocus, shelfReset, state = topShelfScroll.takeIf { initial && topWatchRow == null }) {
                                items(values, key = { it.id }) { app ->
                                    val focus = if (initial && app == values.first()) first else
                                        homeControlFocus.getOrPut("$title:${app.id}") { FocusRequester() }
                                    AppTile(app, focus, modifier = Modifier.width(126.dp), showLabel = false,
                                        onFocus = { previewTarget.value = app.id }, onLongPress = {
                                        origin = focus
                                        selected = app
                                        appOptionsParent = ""
                                        panel = "App options"
                                    }) { launch(app.id) }
                                }
                            }
                        }
                    }

                    fun mediaRow(title: String, values: List<MediaCard>) {
                        if (values.isEmpty()) return
                        item(title) {
                            val label = when (title) {
                                "Stremio · Continue Watching" -> "Continue Watching"
                                "SmartTube · Recommended" -> "Recommended"
                                else -> title
                            }
                            val provider = when (title) {
                                "Stremio · Continue Watching" -> "Stremio"
                                "SmartTube · Recommended" -> "SmartTube"
                                else -> null
                            }
                            Rail(label, horizontalFocus, shelfReset, provider, topShelfScroll.takeIf { title == topWatchRow?.first }) {
                                items(values, key = { it.id }) { card ->
                                    val focus = homeControlFocus.getOrPut(card.id) { FocusRequester() }
                                    val source = card.source.substringBefore(" · ")
                                    val cached by produceState<CatalogEntry?>(null, card) {
                                        value = if (card.usesCatalogArtwork()) feeds.tmdb.match(card, allowNetwork = false) else null
                                    }
                                    MediaTile(card, focus, catalogArtwork = (matches[card] ?: cached)?.tileArtwork,
                                        source = if (title == "Continue Watching") source else null,
                                        onFocus = { previewTarget.value = card.id }) {
                                        origin = focus
                                        if (card.catalog != null) {
                                            details = card.catalog
                                            panel = "Details"
                                        } else launch(card.packageId, card)
                                    }
                                }
                            }
                        }
                    }

                    watchRows.forEach { (title, values) -> mediaRow(title, values) }
                    if (favorites.isEmpty()) {
                        item("Choose favorites") {
                            Box(Modifier.padding(horizontal = shelfGutter, vertical = 10.dp)) {
                                Tile("Choose favorites", first) {
                                    origin = first
                                    favoritesEditorParent = ""
                                    panel = "Edit favorites"
                                }
                            }
                        }
                    } else appRow("Favorites", favorites, true)
                    discoveryOrder.filterNot(hiddenRows::contains).forEach { row ->
                        when (row) {
                            recommendations -> mediaRow("SmartTube · Recommended", recommended)
                            movieRow -> mediaRow(movieRow, trending["movie"].orEmpty())
                            tvRow -> mediaRow(tvRow, trending["tv"].orEmpty())
                        }
                    }
                    }
                    }
                }
            } else if (panel == "Details") {
                details?.let { entry ->
                    val stremio = apps.firstOrNull { it.id == "com.stremio.one" }
                    val icon = packageArtwork(stremio, iconOnly = true)?.icon
                    CatalogDetailsScreen(entry, feeds.tmdb, modalFirst, ::closePanel, icon,
                        openStremio = stremio?.let { app ->
                            { uri ->
                                if (!openInAppTask(Intent(Intent.ACTION_VIEW, uri).setPackage(app.id))) {
                                    notice("Couldn’t open this title in Stremio")
                                }
                            }
                        })
                }
            } else if (panel == "All apps") {
                Column(Modifier.fillMaxSize().background(
                    Brush.verticalGradient(listOf(Color(0xff1a2030), bg), endY = 420f)
                ).padding(horizontal = shelfGutter)) {
                    Row(Modifier.fillMaxWidth().padding(top = 20.dp, bottom = 12.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                        Tile("‹  Home", modalFirst) { closePanel() }
                        Text("All apps", color = primaryText, fontSize = 32.sp, fontFamily = displayFont)
                    }
                    LazyVerticalGrid(
                        columns = GridCells.Adaptive(136.dp), state = drawerScroll,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                        verticalArrangement = Arrangement.spacedBy(13.dp),
                        contentPadding = PaddingValues(top = 6.dp, bottom = 24.dp)
                    ) {
                        items(apps, key = { it.id }) { app ->
                            val focus = homeControlFocus.getOrPut("drawer:${app.id}") { FocusRequester() }
                            AppTile(app, focus, onLongPress = {
                                drawerApp = app.id
                                selected = app
                                appOptionsParent = "All apps"
                                panel = "App options"
                            }, onFocus = { drawerApp = app.id }, modifier = Modifier.fillMaxWidth()) { launch(app.id) }
                        }
                    }
                }
            } else {
                Column(Modifier.fillMaxSize().background(
                    Brush.verticalGradient(listOf(Color(0xff1a2030), bg), endY = 420f)
                ).verticalScroll(rememberScrollState()).padding(horizontal = shelfGutter, vertical = 20.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                        Tile("‹  Back", modalFirst) { closePanel() }
                        Text(panel, color = primaryText, fontSize = 32.sp, fontFamily = displayFont)
                    }
                    when (panel) {
                        "Edit favorites" -> apps.forEach { app ->
                            Setting(app.label, if (app.id in pins) "Pinned" else "Available to pin") {
                                selected = app
                                appOptionsParent = "Edit favorites"
                                panel = "App options"
                            }
                        }
                        "App options" -> selected?.let { app ->
                            Column(Modifier.widthIn(max = 430.dp).padding(top = 6.dp),
                                verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                Row(verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                                    AppTile(app)
                                    Text(app.label, color = primaryText, fontSize = 22.sp, fontWeight = FontWeight.SemiBold)
                                }
                                if (app.id in pins) {
                                    Setting("Move favorite", "Change its position on Home") {
                                        moving = pins
                                        panel = "Move favorite"
                                    }
                                }
                                Setting(
                                    if (app.id in pins) "Unpin from Home" else "Pin to Home",
                                    if (app.id in pins) "Keep it available in All Apps" else "Add it to the end of Favorites"
                                ) {
                                    setPins(if (app.id in pins) pins - app.id else pins + app.id)
                                    finishFavoriteEdit()
                                }
                            }
                        }
                        "Move favorite" -> selected?.let { app ->
                            val visible = pinnedOrder.mapNotNull { id -> apps.find { it.id == id } }
                            val index = visible.indexOfFirst { it.id == app.id }
                            val editScroll = rememberLazyListState()
                            val moveFocus = remember { FocusRequester() }
                            LaunchedEffect(Unit) { withFrameNanos {}; moveFocus.requestFocus() }
                            LaunchedEffect(index) {
                                if (index >= 0 && editScroll.layoutInfo.visibleItemsInfo.none {
                                        it.index == index && it.offset >= editScroll.layoutInfo.viewportStartOffset &&
                                            it.offset + it.size <= editScroll.layoutInfo.viewportEndOffset
                                    }) editScroll.scrollToItem(index)
                            }
                            Text("${app.label} · ${index + 1} of ${visible.size}", color = cream, fontSize = 18.sp)
                            LazyRow(state = editScroll, horizontalArrangement = Arrangement.spacedBy(12.dp),
                                contentPadding = PaddingValues(vertical = 8.dp)) {
                                items(visible, key = { it.id }) { favorite ->
                                    Column(horizontalAlignment = Alignment.CenterHorizontally,
                                        verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                        AppTile(favorite, highlighted = favorite.id == app.id)
                                        Text(favorite.label, color = Color(0xffddd6cd), maxLines = 1, fontSize = 12.sp,
                                            overflow = TextOverflow.Ellipsis)
                                    }
                                }
                            }
                            Text("Left and right move the highlighted app. Back cancels.", color = Color(0xffddd6cd))
                            Tile("Save order", moveFocus, keyAction = { event ->
                                val direction = when (event.key) {
                                    Key.DirectionLeft -> -1
                                    Key.DirectionRight -> 1
                                    else -> 0
                                }
                                if (event.type != KeyEventType.KeyDown || direction == 0) false else {
                                    val draft = moving ?: pins
                                    val installed = apps.mapTo(mutableSetOf()) { it.id }
                                    val available = draft.filter(installed::contains)
                                    val selectedIndex = available.indexOf(app.id)
                                    val neighbor = available.getOrNull(selectedIndex + direction)
                                    if (selectedIndex >= 0 && neighbor != null) {
                                        val old = draft.indexOf(app.id)
                                        val next = draft.indexOf(neighbor)
                                        moving = draft.toMutableList().apply {
                                            this[old] = neighbor
                                            this[next] = app.id
                                        }
                                    }
                                    true
                                }
                            }) { setPins(moving ?: pins); finishFavoriteEdit() }
                        }
                        "Open app" -> selected?.let { app -> Tile("Open " + app.label) { closePanel(); launch(app.id) } }
                        "Home rows" -> (listOf(watchRow) + discoveryOrder).forEachIndexed { index, row ->
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Tile(row + if (row in hiddenRows) " · Hidden" else " · Visible") {
                                    hiddenRows = if (row in hiddenRows) hiddenRows - row else hiddenRows + row
                                    store.edit().putStringSet("hiddenRows", hiddenRows).apply()
                                }
                                if (index > 1) Tile("Move up") {
                                    val position = index - 1
                                    discoveryOrder = discoveryOrder.toMutableList().apply {
                                        add(position - 1, removeAt(position))
                                    }
                                    store.edit().putString("discoveryRowOrder", discoveryOrder.joinToString("|")).apply()
                                }
                            }
                        }
                        "Credits" -> ArtworkCredits()
                        "Sources" -> {
                            Text(status, color = Color.White)
                            Tile("Allow TV listings") { listingsPermission.launch("android.permission.READ_TV_LISTINGS") }
                            Tile("Refresh media") { manual++ }
                            SourceFields(feeds) { manual++ }
                        }
                        "Settings" -> {
                            Row(Modifier.fillMaxWidth().padding(top = 8.dp),
                                horizontalArrangement = Arrangement.spacedBy(20.dp)) {
                                SettingsGroup("Home", Modifier.weight(1f)) {
                                    Setting("Edit favorites", "Pin, remove, or reorder apps") { favoritesEditorParent = "Settings"; panel = "Edit favorites" }
                                    Setting("Home rows", "Choose and reorder your shelves") { panel = "Home rows" }
                                    Setting("Sources", "TV channels and Jellyfin") { panel = "Sources" }
                                    if (BuildConfig.TMDB_ACCESS_TOKEN.isNotEmpty()) {
                                        Setting("Credits", "Artwork from TMDB") { panel = "Credits" }
                                    }
                                }
                                SettingsGroup("System and appearance", Modifier.weight(1f)) {
                                    Setting("Home button", "Set up Screenroom for your remote") { panel = "Home button" }
                                    Setting("Clock format", if (clock24) "24-hour" else "12-hour") {
                                        clock24 = !clock24
                                        store.edit().putBoolean("clock24", clock24).apply()
                                    }
                                    Setting("UI scale", if (compactUi) "Compact" else "Standard", toggleUiScale)
                                    Setting("Ambient glow", if (glow) "On" else "Off") {
                                        glow = !glow
                                        store.edit().putBoolean("glow", glow).apply()
                                    }
                                    Setting("Android Settings", "Network, accounts, and device settings") {
                                        openInAppTask(Intent(Settings.ACTION_SETTINGS))
                                    }
                                }
                            }
                        }
                        "Home button" -> {
                            val home = remember(foreground) {
                                val manager = packageManager
                                manager.resolveActivity(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME), 0)
                                    ?.activityInfo?.applicationInfo?.loadLabel(manager)?.toString()
                            }
                            val overlay = remember(foreground) { Settings.canDrawOverlays(this@MainActivity) }
                            val services = remember(foreground) {
                                Settings.Secure.getString(contentResolver, Settings.Secure.ENABLED_ACCESSIBILITY_SERVICES)
                                    .orEmpty().split(':')
                            }
                            val enabled = services.any { it.startsWith("$packageName/") }
                            val projectivyEnabled = services.any { it.startsWith("com.spocky.projengmenu/") }
                            Text("Android Home · " + (home ?: "Unavailable"), color = Color(0xffe7ddd0))
                            Tile("Choose Android Home") {
                                val role = getSystemService(RoleManager::class.java)
                                if (!role.isRoleAvailable(RoleManager.ROLE_HOME) || !open(role.createRequestRoleIntent(RoleManager.ROLE_HOME))) {
                                    if (!open(Intent(Settings.ACTION_HOME_SETTINGS))) notice("Home settings unavailable")
                                }
                            }
                            Spacer(Modifier.height(6.dp))
                            Text("Physical Home button", fontSize = 20.sp, fontWeight = FontWeight.SemiBold, color = cream)
                            Text("On Xiaomi, grant display access and enable Screenroom’s accessibility service. Turn off Projectivy’s override before testing the remote.",
                                Modifier.widthIn(max = 520.dp), color = Color(0xffe7ddd0), fontSize = 14.sp)
                            Tile("Display over other apps · " + if (overlay) "Allowed" else "Off") {
                                if (!open(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, android.net.Uri.parse("package:$packageName")))) {
                                    notice("Special app access is unavailable on this TV")
                                }
                            }
                            Tile("Screenroom accessibility · " + if (enabled) "Enabled" else "Off") {
                                open(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
                            }
                            if (projectivyEnabled) Text("Projectivy’s accessibility service is enabled.", color = Color(0xffe7ddd0))

                        }
                    }
                }
            }
        }
    }

    @Composable
    private fun SettingsGroup(title: String, modifier: Modifier, content: @Composable ColumnScope.() -> Unit) {
        Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(title, Modifier.padding(start = 4.dp, bottom = 3.dp), color = secondaryText,
                fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
            content()
        }
    }

    @Composable
    private fun Setting(title: String, subtitle: String, action: () -> Unit) {
        var focused by remember { mutableStateOf(false) }
        Row(Modifier.fillMaxWidth().onFocusChanged { focused = it.isFocused }
            .tvFocus(focused).background(surfaceColor)
            .clickable(onClick = action).padding(horizontal = 15.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(title, color = primaryText, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                Text(subtitle, color = secondaryText, fontSize = 12.sp)
            }
            Text("›", Modifier.padding(start = 10.dp), color = secondaryText, fontSize = 20.sp)
        }
    }

    @Composable
    private fun ToolbarButton(label: String, focus: FocusRequester, onDown: () -> Unit, action: () -> Unit) {
        var focused by remember { mutableStateOf(false) }
        Box(Modifier.height(36.dp).focusRequester(focus).onPreviewKeyEvent { event ->
            if (event.key != Key.DirectionDown) return@onPreviewKeyEvent false
            if (event.type == KeyEventType.KeyDown && event.nativeKeyEvent.repeatCount == 0) onDown()
            true
        }.onFocusChanged { focused = it.isFocused }.tvFocus(focused, controlShape)
            .clickable(onClick = action).padding(horizontal = 14.dp), contentAlignment = Alignment.Center) {
            Text(label, color = primaryText,
                fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
        }
    }

    @Composable
    private fun packageArtwork(app: TvApp?, iconOnly: Boolean = false): AppArtwork? {
        val configuration = LocalConfiguration.current
        val key = remember(app, iconOnly, configuration) {
            app?.let {
                ArtworkKey(it.id, it.intent.component.takeUnless { iconOnly }, it.lastUpdate,
                    Configuration(configuration))
            }
        }
        return key(key) {
            val artwork by produceState(key?.let(appArtwork::get), key) {
                if (key == null || value != null) return@produceState
                val load = artworkLoads.getOrPut(key) {
                    lifecycleScope.async {
                        try {
                            withContext(Dispatchers.IO) {
                                val banner = key.component?.let { component ->
                                    runCatching { packageManager.getActivityBanner(component) }.getOrNull()
                                        ?: runCatching { packageManager.getApplicationBanner(key.packageId) }.getOrNull()
                                }
                                val icon = if (banner == null) {
                                    runCatching { packageManager.getApplicationIcon(key.packageId) }.getOrNull()
                                } else null
                                AppArtwork(banner, icon)
                            }.also { appArtwork.put(key, it) }
                        } finally {
                            artworkLoads.remove(key)
                        }
                    }
                }
                value = load.await()
            }
            artwork
        }
    }

    @Composable
    private fun AppTile(app: TvApp, focus: FocusRequester? = null, onLongPress: (() -> Unit)? = null,
        onFocus: () -> Unit = {}, modifier: Modifier = Modifier.width(154.dp), highlighted: Boolean = false,
        showLabel: Boolean = true, action: (() -> Unit)? = null) {
        var focused by remember { mutableStateOf(false) }
        val artwork = packageArtwork(app)
        val banner = artwork?.banner
        val icon = artwork?.icon
        val tile = modifier.aspectRatio(16f / 9f)
            .tvFocus(focused, highlighted = highlighted).background(surfaceColor)
        val interaction = if (focus != null && action != null) {
            Modifier.focusRequester(focus).onFocusChanged { focused = it.isFocused; if (focused) onFocus() }
                .semantics { contentDescription = app.label }
                .combinedClickable(onClick = action, onLongClick = onLongPress)
        } else Modifier
        Box(tile.then(interaction), contentAlignment = Alignment.Center) {
            if (banner != null) {
                AsyncImage(banner, null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
            } else {
                Row(Modifier.padding(horizontal = 10.dp), verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    icon?.let { AsyncImage(it, null, Modifier.size(if (showLabel) 30.dp else 40.dp)) }
                    if (showLabel || icon == null) {
                        Text(app.label, color = primaryText, fontSize = 13.sp, fontWeight = FontWeight.SemiBold,
                            maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
    }

    @Composable
    private fun Rail(label: String, horizontalFocus: BringIntoViewSpec, reset: Int, provider: String? = null,
        state: LazyListState? = null,
        body: androidx.compose.foundation.lazy.LazyListScope.() -> Unit) {
        Row(Modifier.padding(start = shelfGutter, top = 14.dp, bottom = 3.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
            Text(label, color = primaryText, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            provider?.let { Text(it, color = secondaryText, fontSize = 11.sp) }
        }
        CompositionLocalProvider(LocalBringIntoViewSpec provides horizontalFocus) {
            key(reset) {
                LazyRow(state = state ?: rememberLazyListState(),
                    contentPadding = PaddingValues(horizontal = shelfGutter, vertical = 6.dp),
                    horizontalArrangement = Arrangement.spacedBy(14.dp), content = body)
            }
        }
    }

    @Composable
    private fun Tile(label: String, focus: FocusRequester = remember { FocusRequester() },
        keyAction: (KeyEvent) -> Boolean = { false }, action: () -> Unit) {
        var focused by remember { mutableStateOf(false) }
        Box(Modifier.heightIn(min = 40.dp).focusRequester(focus)
            .onFocusChanged { focused = it.isFocused }.onPreviewKeyEvent(keyAction)
            .tvFocus(focused).background(surfaceColor)
            .clickable(onClick = action).padding(horizontal = 14.dp, vertical = 9.dp),
            contentAlignment = Alignment.CenterStart) {
            MediaTitle(label)
        }
    }
}
