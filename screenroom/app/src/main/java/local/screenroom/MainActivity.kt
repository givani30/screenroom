package local.screenroom

import android.app.role.RoleManager
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas as BitmapCanvas
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.RadialGradient
import android.graphics.Shader
import android.graphics.drawable.BitmapDrawable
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
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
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
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.zIndex
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import coil.request.ImageRequest
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.input.key.*
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.unit.*
import androidx.tv.material3.*
import androidx.palette.graphics.Palette
import coil.compose.AsyncImage
import coil.imageLoader
import coil.request.SuccessResult
import coil.size.Precision
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.coroutines.launch
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

private val canvasColor = Color(0xff0a0d13)
private val surfaceColor = Color(0xff181d26)
private val primaryText = Color(0xfff1f0ee)
private val secondaryText = Color(0xffaeb5c0)
private val focusColor = Color(0xffe6ebf4)
private val cardShape = RoundedCornerShape(9.dp)
private val controlShape = RoundedCornerShape(50)
private val mediaScrim = Brush.verticalGradient(.42f to Color.Transparent, 1f to Color(0xd8090c12))
private val shelfGutter = 36.dp
private const val focusDuration = 190
private const val previewDuration = 230
private const val immersiveBackdropHeight = .79f
private const val reducedBackdropHeight = .49f

@Composable
private fun Modifier.tvFocus(focused: Boolean, shape: RoundedCornerShape = cardShape,
    highlighted: Boolean = false): Modifier {
    val progress = animateFloatAsState(if (focused) 1f else 0f,
        tween(focusDuration, easing = FastOutSlowInEasing), label = "Focus")
    return zIndex(if (focused) 1f else 0f)
        .graphicsLayer {
            val fraction = progress.value
            scaleX = 1f + fraction * .026f
            scaleY = scaleX
            shadowElevation = 8.dp.toPx() * fraction
            this.shape = shape
            clip = true
            ambientShadowColor = focusColor.copy(alpha = .45f)
            spotShadowColor = focusColor.copy(alpha = .34f)
        }
        .drawWithCache {
            val outline = shape.createOutline(size, layoutDirection, this)
            val stroke = Stroke(width = 2.dp.toPx())
            val illumination = Brush.verticalGradient(listOf(Color.White, Color.Transparent))
            onDrawWithContent {
                drawContent()
                val fraction = progress.value
                if (fraction > 0f) drawRect(illumination, alpha = .08f * fraction)
                if (highlighted || fraction > 0f) {
                    // The layer clips the outer half of the stroke, leaving a 1 dp ring.
                    val alpha = if (highlighted) .6f else fraction * .84f
                    drawOutline(outline, focusColor.copy(alpha = alpha), style = stroke)
                }
            }
        }
}

private val displayFont = FontFamily(Font(R.font.instrument_serif))
@OptIn(androidx.compose.ui.text.ExperimentalTextApi::class)
private val interfaceFont = FontFamily(
    listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold, FontWeight.Bold).map { weight ->
        Font(R.font.manrope, weight = weight, variationSettings = FontVariation.Settings(FontVariation.weight(weight.weight)))
    }
)
private val neutralAccent = Color(0xff687894)

private data class HeroScene(
    val card: MediaCard? = null,
    val backdrop: ImageBitmap? = null,
    val needsCatalogBackdrop: Boolean = false
)

private data class RenderedBackdrop(val image: ImageBitmap, val wide: Boolean)

private data class BackdropKey(val artwork: List<String>, val immersive: Boolean, val aspect: Float,
    val textHeavy: Boolean, val stremio: Boolean, val ambientFallback: Boolean)

data class TvApp(val id: String, val label: String, val intent: Intent)
class HomeActivity : MainActivity()

@OptIn(ExperimentalTvMaterial3Api::class, ExperimentalFoundationApi::class)
open class MainActivity : ComponentActivity() {
    private val store by lazy { getSharedPreferences("screenroom", MODE_PRIVATE) }
    private val feeds by lazy { Feeds(this) }
    private val artworkColors = LruCache<String, Color>(24)
    private val backdrops = object : LruCache<BackdropKey, RenderedBackdrop>(16 * 1024 * 1024) {
        override fun sizeOf(key: BackdropKey, value: RenderedBackdrop): Int = value.image.width * value.image.height * 4
    }
    private val icons = mutableMapOf<String, android.graphics.drawable.Drawable?>()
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
                        Intent(query).setClassName(id, it.activityInfo.name))
                }.distinctBy { it.id }.sortedBy { it.label.lowercase() }
            }
            if (installed.size != apps.size || installed.zip(apps).any { (new, old) ->
                new.id != old.id || new.label != old.label || !new.intent.filterEquals(old.intent)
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
        val defaultRows = listOf("Continue Watching", "Recommendations")
        var rowOrder by remember { mutableStateOf(store.getString("rowOrder", null)?.split('|')?.filter { it in defaultRows } ?: defaultRows) }
        var hiddenRows by remember { mutableStateOf(store.getStringSet("hiddenRows", emptySet()).orEmpty().intersect(defaultRows.toSet())) }
        var clock24 by remember { mutableStateOf(store.getBoolean("clock24", true)) }
        var glow by remember { mutableStateOf(store.getBoolean("glow", true)) }
        var manual by remember { mutableIntStateOf(0) }
        val listingsPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
            if (allowed) manual++
        }
        val cards by feeds.cards.collectAsState()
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
        val watchRows = remember(cards) {
            listOf("Continue Watching" to cards.filter { it.played != null },
                "Stremio · Continue Watching" to cards.filter { it.played == null && it.packageId == "com.stremio.one" })
        }
        val recommended = remember(cards) {
            cards.filter { it.played == null && it.source == "SmartTube · Recommended" }
        }
        val scene = remember { mutableStateOf(HeroScene()) }
        val config = LocalConfiguration.current
        val aspect = config.screenWidthDp.toFloat() / config.screenHeightDp.coerceAtLeast(1)
        val backdropHeight = if (glow) immersiveBackdropHeight else reducedBackdropHeight
        val bg = canvasColor
        val catalogScene = remember(cards, glow, aspect) { mutableStateOf<HeroScene?>(null) }
        val displayScene = remember(catalogScene) {
            derivedStateOf {
                val publisherScene = scene.value
                catalogScene.value?.takeIf { it.card == publisherScene.card } ?: publisherScene
            }
        }
        LaunchedEffect(cards, glow, aspect) {
            snapshotFlow { previewTarget.value }.collectLatest { id ->
                val card = cards.find { it.id == id } ?: cards.firstOrNull()
                if (card != null && card.id == id) delay(150)
                scene.value = loadHero(card, glow, aspect, bg)
            }
        }
        if (BuildConfig.TMDB_ACCESS_TOKEN.isNotEmpty()) {
            LaunchedEffect(catalogScene) {
                snapshotFlow {
                    scene.value.takeIf { it.needsCatalogBackdrop &&
                        (previewTarget.value == null || it.card?.id == previewTarget.value) }?.card
                }.collectLatest { card ->
                    if (card == null) return@collectLatest
                    val artwork = feeds.findTmdbBackdrop(card.artworkTitle) ?: return@collectLatest
                    loadHero(card, glow, aspect, bg, catalogArtwork = artwork)
                        .takeIf { it.backdrop != null }?.let { catalogScene.value = it }
                }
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

        fun finishFavoriteEdit() {
            moving = null
            panel = appOptionsParent
            if (panel.isEmpty()) {
                scope.launch { scroll.scrollToItem(0); withFrameNanos {}; first.requestFocus() }
            }
        }

        LaunchedEffect(foreground, manual) { feeds.refresh(manual > 0 && feeds.manualRequest != manual); feeds.manualRequest = manual }
        LaunchedEffect(clock24) {
            while (true) {
                clock = SimpleDateFormat(if (clock24) "HH:mm" else "h:mm a", Locale.getDefault()).format(Date())
                delay(15_000)
            }
        }
        LaunchedEffect(favorites.firstOrNull()?.id) {
            if (panel.isEmpty() && origin == null && !scroll.canScrollBackward) {
                withFrameNanos {}
                runCatching { first.requestFocus() }
            }
        }
        LaunchedEffect(homePress) {
            if (homePress == 0) return@LaunchedEffect
            panel = ""
            moving = null
            origin = null
            previewTarget.value = null
            shelfReset++
            scroll.scrollToItem(0)
            withFrameNanos {}
            runCatching { first.requestFocus() }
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
                        runCatching { first.requestFocus() }
                    }
                }
                else -> runCatching { modalFirst.requestFocus() }
            }
        }

        BackHandler(panel.isNotEmpty() || scroll.canScrollBackward) {
            if (panel.isNotEmpty()) closePanel()
            else scope.launch {
                previewTarget.value = null
                shelfReset++
                scroll.scrollToItem(0)
                withFrameNanos {}
                first.requestFocus()
            }
        }
        Box(Modifier.fillMaxSize().background(bg)) {
            if (panel.isEmpty()) {
                HeroBackdrop(displayScene, if (displayScene.value.card == null) .38f else backdropHeight, bg, Modifier.matchParentSize())
                Column(Modifier.fillMaxSize()) {
                    BoxWithConstraints(Modifier.fillMaxWidth().weight(if (displayScene.value.card == null) .27f else .43f)) {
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
                                        ToolbarButton("All apps", all, first) { origin = all; panel = "All apps" }
                                        val settings = homeControlFocus.getOrPut("settings") { FocusRequester() }
                                        ToolbarButton("Settings", settings, first) { origin = settings; panel = "Settings" }
                                    }
                                    Text(clock, Modifier.padding(start = 9.dp), color = Color(0xfff0e9de), fontSize = 14.sp, fontWeight = FontWeight.Medium)
                                }
                                Spacer(Modifier.weight(1f))
                                Crossfade(displayScene.value.card, animationSpec = tween(focusDuration), label = "Preview text") { card ->
                                    Column { HeroCopy(card, compactHero, tightHero) }
                                }
                            }
                        }
                    }

                    CompositionLocalProvider(LocalBringIntoViewSpec provides shelfFocus) {
                    LazyColumn(
                        Modifier.fillMaxWidth().weight(if (displayScene.value.card == null) .73f else .57f).drawWithContent {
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
                            Rail(title, horizontalFocus, shelfReset) {
                                items(values, key = { it.id }) { app ->
                                    val focus = if (initial && app == values.first()) first else
                                        homeControlFocus.getOrPut("$title:${app.id}") { FocusRequester() }
                                    AppTile(app, focus, modifier = Modifier.width(126.dp), showLabel = false, onLongPress = {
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
                            Rail(label, horizontalFocus, shelfReset, provider) {
                                items(values, key = { it.id }) { card ->
                                    val focus = homeControlFocus.getOrPut(card.id) { FocusRequester() }
                                    val source = card.source.substringBefore(" · ")
                                    MediaTile(card, focus,
                                        source = if (title == "Continue Watching") source else null,
                                        onFocus = { previewTarget.value = card.id }) {
                                        origin = focus
                                        launch(card.packageId, card)
                                    }
                                }
                            }
                        }
                    }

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
                    rowOrder.filterNot(hiddenRows::contains).forEach { row ->
                        when (row) {
                            "Continue Watching" -> watchRows.forEach { (title, values) -> mediaRow(title, values) }
                            "Recommendations" -> mediaRow("SmartTube · Recommended", recommended)
                        }
                    }
                    }
                    }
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
                        "Home rows" -> rowOrder.forEachIndexed { index, row ->
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Tile(row + if (row in hiddenRows) " · Hidden" else " · Visible") {
                                    hiddenRows = if (row in hiddenRows) hiddenRows - row else hiddenRows + row
                                    store.edit().putStringSet("hiddenRows", hiddenRows).apply()
                                }
                                if (index > 0) Tile("Move up") {
                                    rowOrder = rowOrder.toMutableList().apply { add(index - 1, removeAt(index)) }
                                    store.edit().putString("rowOrder", rowOrder.joinToString("|")).apply()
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
    private fun ToolbarButton(label: String, focus: FocusRequester, shelf: FocusRequester, action: () -> Unit) {
        var focused by remember { mutableStateOf(false) }
        Box(Modifier.height(36.dp).focusRequester(focus).focusProperties { down = shelf }
            .onFocusChanged { focused = it.isFocused }.tvFocus(focused, controlShape)
            .clickable(onClick = action).padding(horizontal = 14.dp), contentAlignment = Alignment.Center) {
            Text(label, color = primaryText,
                fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
        }
    }

    @Composable
    private fun AppTile(app: TvApp, focus: FocusRequester? = null, onLongPress: (() -> Unit)? = null,
        onFocus: () -> Unit = {}, modifier: Modifier = Modifier.width(154.dp), highlighted: Boolean = false,
        showLabel: Boolean = true, action: (() -> Unit)? = null) {
        var focused by remember { mutableStateOf(false) }
        val banner = remember(app.id, app.intent.component) {
            app.intent.component?.let { component ->
                runCatching { packageManager.getActivityBanner(component) }.getOrNull()
            } ?: runCatching { packageManager.getApplicationBanner(app.id) }.getOrNull()
        }
        val icon = if (banner == null) remember(app.id) {
            icons.getOrPut(app.id) {
                runCatching { packageManager.getApplicationIcon(app.id) }.getOrNull()
            }
        } else null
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
    private fun HeroBackdrop(scene: State<HeroScene>, heightFraction: Float, bg: Color, modifier: Modifier) {
        BoxWithConstraints(modifier) {
            val artwork = Modifier.fillMaxWidth().height(maxHeight * heightFraction)
            Crossfade(scene.value.backdrop, modifier = artwork,
                animationSpec = tween(previewDuration), label = "Preview artwork") { backdrop ->
                BackdropLayer(backdrop, bg, Modifier.fillMaxSize())
            }
        }
    }

    @Composable
    private fun BackdropLayer(backdrop: ImageBitmap?, bg: Color, modifier: Modifier) {
        if (backdrop != null) {
            Image(backdrop, null, modifier, contentScale = ContentScale.FillBounds)
        } else {
            Box(modifier.clipToBounds().background(bg)) {
                Image(painterResource(R.drawable.backdrop), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                Box(Modifier.matchParentSize().background(Brush.verticalGradient(listOf(bg.copy(alpha = .65f), bg))))
            }
        }
    }

    @Composable
    private fun HeroCopy(card: MediaCard?, compactHero: Boolean, tightHero: Boolean) {
        val title = card?.title ?: return
        val fontSize = if (tightHero) 27.sp else if (compactHero) 36.sp else 44.sp
        Text(title, Modifier.fillMaxWidth(.50f),
            color = primaryText, fontSize = fontSize, fontFamily = displayFont,
            maxLines = if (tightHero) 1 else 2, letterSpacing = (-.6).sp,
            lineHeight = fontSize, overflow = TextOverflow.Ellipsis)
    }

    private fun MediaCard.usesCatalogArtwork() = played != null || source.endsWith("Continue Watching")

    private suspend fun loadHero(card: MediaCard?, glow: Boolean, aspect: Float, bg: Color,
        catalogArtwork: String? = null): HeroScene {
        if (card == null) return HeroScene()
        val candidates = if (catalogArtwork != null) listOf(catalogArtwork)
            else (card.heroArtwork.take(2) + listOfNotNull(card.artwork)).distinct()
        val alternatives = candidates.filter { it != card.artwork }
        val textHeavy = card.source.startsWith("SmartTube")
        val stremio = card.packageId == "com.stremio.one"
        val ambientFallback = card.usesCatalogArtwork() && !stremio && catalogArtwork == null
        val key = BackdropKey(candidates, glow, aspect, textHeavy, stremio, ambientFallback)
        backdrops.get(key)?.let { cached ->
            return HeroScene(card, cached.image, catalogArtwork == null && card.usesCatalogArtwork() && !cached.wide)
        }
        var fallback: Pair<String, Bitmap>? = null
        var fullBleed: Pair<String, Bitmap>? = null
        for (uri in candidates) {
            val request = ImageRequest.Builder(this).data(uri)
                .size(1280, 720).precision(Precision.INEXACT).allowHardware(false).build()
            val timeout = when {
                catalogArtwork != null -> 2500L
                uri in alternatives -> 850L
                else -> 1700L
            }
            val result = withTimeoutOrNull(timeout) {
                imageLoader.execute(request)
            } as? SuccessResult
            val bitmap = (result?.drawable as? BitmapDrawable)?.bitmap ?: continue
            // Alternate video URLs can resolve to a low-resolution placeholder.
            if (textHeavy && uri in alternatives && bitmap.width < 480) continue
            if (textHeavy || (bitmap.width >= 960 && bitmap.width >= bitmap.height * 1.5f)) {
                fullBleed = uri to bitmap
                break
            }
            if (fallback == null) fallback = uri to bitmap
        }
        val (uri, bitmap) = fullBleed ?: fallback?.takeIf { catalogArtwork == null }
            ?: return HeroScene(card, needsCatalogBackdrop = catalogArtwork == null && card.usesCatalogArtwork())
        val framed = textHeavy || (!stremio && fullBleed == null)
        val ambientOnly = ambientFallback && fullBleed == null
        return withContext(Dispatchers.Default) {
            val accent = if (glow) artworkColors.get(uri) ?: run {
                val palette = Palette.from(bitmap).resizeBitmapArea(4096).maximumColorCount(12).generate()
                Color(palette.getMutedColor(palette.getVibrantColor(palette.getDominantColor(neutralAccent.toArgb()))))
                    .also { artworkColors.put(uri, it) }
            } else neutralAccent
            val art = renderBackdrop(bitmap, accent, bg, glow, aspect, framed, ambientOnly).asImageBitmap()
            backdrops.put(key, RenderedBackdrop(art, fullBleed != null))
            android.util.Log.d("ScreenroomArtwork",
                "${card.packageId} source ${bitmap.width}x${bitmap.height} → backdrop ${art.width}x${art.height} · " +
                    if (catalogArtwork != null) "TMDB backdrop"
                    else if (uri in alternatives) "alternate artwork" else "publisher artwork")
            HeroScene(card, art, catalogArtwork == null && card.usesCatalogArtwork() && fullBleed == null)
        }
    }

    private fun renderBackdrop(
        source: Bitmap, accent: Color, bg: Color, glow: Boolean, aspect: Float, framed: Boolean, ambientOnly: Boolean
    ): Bitmap {
        val width = source.width.coerceIn(960, 1280)
        val height = (width * (if (glow) immersiveBackdropHeight else reducedBackdropHeight) / aspect.coerceAtLeast(1f)).toInt().coerceAtLeast(1)
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val canvas = BitmapCanvas(bitmap)
        if (framed) {
            drawFramedArtwork(canvas, source, bg, accent, glow, ambientOnly)
            return bitmap
        }
        val scale = maxOf(width.toFloat() / source.width, height.toFloat() / source.height)
        val left = (width - source.width * scale) / 2
        val top = (height - source.height * scale) / 2
        val paint = Paint(Paint.FILTER_BITMAP_FLAG)
        canvas.drawBitmap(source, null, RectF(left, top, width - left, height - top), paint)
        paint.shader = LinearGradient(0f, 0f, width.toFloat(), 0f,
            intArrayOf(0xf2101214.toInt(), 0xb0101214.toInt(), 0x10101214),
            floatArrayOf(0f, .42f, 1f), Shader.TileMode.CLAMP)
        canvas.drawPaint(paint)
        val tones = if (glow) intArrayOf(0xb0101214.toInt(), 0,
            bg.copy(alpha = .34f).toArgb(), lerp(bg, accent, .13f).copy(alpha = .82f).toArgb(), bg.toArgb())
        else intArrayOf(0xb0101214.toInt(), 0, bg.toArgb())
        val stops = if (glow) floatArrayOf(0f, .24f, .47f, .76f, 1f) else floatArrayOf(0f, .36f, 1f)
        paint.shader = LinearGradient(0f, 0f, 0f, height.toFloat(), tones, stops, Shader.TileMode.CLAMP)
        canvas.drawPaint(paint)
        return bitmap
    }

    private fun drawFramedArtwork(canvas: BitmapCanvas, source: Bitmap, bg: Color, accent: Color, glow: Boolean,
        ambientOnly: Boolean) {
        val width = canvas.width.toFloat()
        val height = canvas.height.toFloat()
        val headerHeight = if (glow) height * (.43f / immersiveBackdropHeight) else height
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        paint.shader = RadialGradient(width * .77f, headerHeight * .42f, width * .62f,
            intArrayOf(lerp(bg, accent, if (glow) .46f else .25f).toArgb(), bg.toArgb()),
            null, Shader.TileMode.CLAMP)
        canvas.drawPaint(paint)
        paint.shader = LinearGradient(0f, 0f, 0f, height,
            intArrayOf(0xaa101214.toInt(), 0, bg.toArgb()),
            floatArrayOf(0f, .29f, 1f), Shader.TileMode.CLAMP)
        canvas.drawPaint(paint)

        if (ambientOnly) return

        val scale = minOf(width * .43f / source.width, headerHeight * .70f / source.height)
        val thumbnailWidth = source.width * scale
        val thumbnailHeight = source.height * scale
        val left = width * .76f - thumbnailWidth / 2
        val top = headerHeight * .62f - thumbnailHeight / 2
        val frame = RectF(left, top, left + thumbnailWidth, top + thumbnailHeight)
        val radius = width * .012f
        val matrix = Matrix().apply {
            setScale(scale, scale)
            postTranslate(left, top)
        }
        paint.shader = BitmapShader(source, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).apply {
            setLocalMatrix(matrix)
        }
        canvas.drawRoundRect(frame, radius, radius, paint)
        paint.shader = null
        paint.color = 0x48ffffff
        paint.strokeWidth = width / 900
        paint.style = Paint.Style.STROKE
        canvas.drawRoundRect(frame, radius, radius, paint)
    }

    @Composable
    private fun Artwork(uris: List<String>, modifier: Modifier) {
        val context = LocalContext.current
        var index by remember(uris) { mutableIntStateOf(0) }
        val uri = uris.getOrNull(index) ?: return
        val request = remember(context, uri) {
            ImageRequest.Builder(context).data(uri).size(400, 225)
                .allowHardware(true).crossfade(false).build()
        }
        AsyncImage(request, null, modifier, contentScale = ContentScale.Crop, onError = {
            // Advance only if this request is still the active candidate.
            if (uris.getOrNull(index) == uri && index < uris.lastIndex) index++
        })
    }

    @Composable
    private fun Rail(label: String, horizontalFocus: BringIntoViewSpec, reset: Int, provider: String? = null,
        body: androidx.compose.foundation.lazy.LazyListScope.() -> Unit) {
        Row(Modifier.padding(start = shelfGutter, top = 14.dp, bottom = 3.dp),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
            Text(label, color = primaryText, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            provider?.let { Text(it, color = secondaryText, fontSize = 11.sp) }
        }
        CompositionLocalProvider(LocalBringIntoViewSpec provides horizontalFocus) {
            key(reset) {
                LazyRow(contentPadding = PaddingValues(horizontal = shelfGutter, vertical = 6.dp),
                    horizontalArrangement = Arrangement.spacedBy(14.dp), content = body)
            }
        }
    }

    @Composable
    private fun MediaTile(card: MediaCard, focus: FocusRequester, source: String?,
        onFocus: () -> Unit, action: () -> Unit) {
        var focused by remember { mutableStateOf(false) }
        Box(Modifier.width(198.dp).aspectRatio(16f / 9f)
            .focusRequester(focus).onFocusChanged { focused = it.isFocused; if (focused) onFocus() }
            .tvFocus(focused).background(surfaceColor).clickable(onClick = action)) {
            val artwork = remember(card) {
                val isContinueWatching = card.played != null || card.source.endsWith("Continue Watching")
                val preferred = if (isContinueWatching) card.heroArtwork else emptyList()
                (preferred + listOfNotNull(card.artwork)).distinct()
            }
            Artwork(artwork, Modifier.fillMaxSize())
            Box(Modifier.matchParentSize().background(mediaScrim))
            Column(Modifier.align(Alignment.BottomStart).fillMaxWidth().padding(10.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp)) {
                MediaTitle(card.title)
                source?.let { Text(it, color = secondaryText, fontSize = 10.sp, maxLines = 1) }
                card.progress?.let { fraction ->
                    Box(Modifier.padding(top = 3.dp).fillMaxWidth().height(2.dp)
                        .clip(controlShape).background(Color(0x36ffffff))) {
                        Box(Modifier.fillMaxWidth(fraction.coerceIn(0f, 1f)).fillMaxHeight()
                            .background(Color(0xa8e6ebf4), controlShape))
                    }
                }
            }
        }
    }

    @Composable
    private fun MediaTitle(title: String) {
        Text(title, color = primaryText, fontSize = 14.sp, fontWeight = FontWeight.SemiBold,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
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
