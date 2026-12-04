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
import androidx.compose.ui.geometry.CornerRadius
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
    val backdrop: ImageBitmap? = null
)

private data class BackdropKey(val artwork: List<String>, val immersive: Boolean, val aspect: Float, val textHeavy: Boolean)

data class TvApp(val id: String, val label: String, val intent: Intent)
class HomeActivity : MainActivity()

@OptIn(ExperimentalTvMaterial3Api::class, ExperimentalFoundationApi::class)
open class MainActivity : ComponentActivity() {
    private val store by lazy { getSharedPreferences("screenroom", MODE_PRIVATE) }
    private val feeds by lazy { Feeds(this) }
    private val artworkColors = LruCache<String, Color>(24)
    private val backdrops = object : LruCache<BackdropKey, ImageBitmap>(6 * 1024 * 1024) {
        override fun sizeOf(key: BackdropKey, value: ImageBitmap): Int = value.width * value.height * 4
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
            MaterialTheme(typography = base.copy(
                bodyLarge = base.bodyLarge.copy(fontFamily = interfaceFont),
                bodyMedium = base.bodyMedium.copy(fontFamily = interfaceFont),
                labelLarge = base.labelLarge.copy(fontFamily = interfaceFont)
            )) { Screen() }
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
    private fun Screen() {
        var pins by remember { mutableStateOf(store.getString("pins", null)?.split(',') ?: defaults) }
        var recent by remember { mutableStateOf(store.getString("recent", "")!!.split(',')) }
        var panel by remember { mutableStateOf("") }
        var appOptionsParent by remember { mutableStateOf("") }
        var drawerApp by remember { mutableStateOf<String?>(null) }
        var selected by remember { mutableStateOf<TvApp?>(null) }
        var moving by remember { mutableStateOf<List<String>?>(null) }
        val defaultRows = listOf("Continue Watching", "Recommendations", "Recently used", "More apps")
        var rowOrder by remember { mutableStateOf(store.getString("rowOrder", null)?.split('|') ?: defaultRows) }
        var hiddenRows by remember { mutableStateOf(store.getStringSet("hiddenRows", emptySet()).orEmpty()) }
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
        val backdropHeight = if (glow) .67f else .41f
        val bg = Color(0xff101214)
        LaunchedEffect(cards, glow, aspect) {
            snapshotFlow { previewTarget.value }.collectLatest { id ->
                val card = cards.find { it.id == id } ?: cards.firstOrNull()
                if (card != null && card.id == id) delay(180)
                scene.value = loadHero(card, glow, aspect, bg)
            }
        }
        val cream = Color(0xffffdb99)
        var clock by remember { mutableStateOf("") }
        val pinnedOrder = moving ?: pins

        fun setPins(value: List<String>) {
            pins = value
            store.edit().putString("pins", value.joinToString(",")).apply()
        }

        fun rememberApp(id: String) {
            recent = (listOf(id) + recent.filter { it.isNotBlank() && it != id }).take(3)
            store.edit().putString("recent", recent.joinToString(",")).apply()
        }

        fun launch(id: String, card: MediaCard? = null) {
            val app = apps.find { it.id == id }
            if (card?.link != null && card.launchIntent()?.let { openInAppTask(it) } == true) {
                rememberApp(id)
            } else if (card?.link != null && app != null) {
                panel = "Open app"
                selected = app
            } else if (app != null && openInAppTask(app.intent, launcherEntry = true)) {
                rememberApp(id)
            } else notice("App unavailable")
        }

        fun closePanel() {
            moving = null
            panel = when (panel) {
                "Home rows", "Sources", "Edit favorites", "Home button" -> "Settings"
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
                HeroBackdrop(scene, backdropHeight, bg, Modifier.matchParentSize())
                Column(Modifier.fillMaxSize()) {
                    BoxWithConstraints(Modifier.fillMaxWidth().weight(.41f)) {
                        val compactHero = maxHeight < 235.dp
                        Box(Modifier.fillMaxSize()) {
                            Column(Modifier.fillMaxSize().padding(start = 36.dp, end = 36.dp, top = 12.dp, bottom = 19.dp)) {
                                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                    Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                                        Text("Screenroom", color = Color(0xfffaf5e9), fontSize = 22.sp,
                                            fontWeight = FontWeight.Bold, letterSpacing = (-.65).sp)
                                        Text(".", color = cream, fontSize = 22.sp, fontWeight = FontWeight.Bold)
                                    }
                                    val all = homeControlFocus.getOrPut("all") { FocusRequester() }
                                    ToolbarIcon("All apps", if (favorites.isEmpty()) first else all, grid = true) { origin = if (favorites.isEmpty()) first else all; panel = "All apps" }
                                    val settings = homeControlFocus.getOrPut("settings") { FocusRequester() }
                                    ToolbarIcon("Settings", settings) { origin = settings; panel = "Settings" }
                                    Text(clock, Modifier.padding(start = 9.dp), color = Color(0xfff0e9de), fontSize = 14.sp, fontWeight = FontWeight.Medium)
                                }
                                Spacer(Modifier.weight(1f))
                                HeroCopy(scene, cream, compactHero)
                            }
                        }
                    }

                    CompositionLocalProvider(LocalBringIntoViewSpec provides shelfFocus) {
                    LazyColumn(
                        Modifier.fillMaxWidth().weight(.59f).drawWithContent {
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
                                    AppTile(app, focus, onLongPress = {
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
                            Rail(title, horizontalFocus, shelfReset) {
                                items(values, key = { it.id }) { card ->
                                    val focus = homeControlFocus.getOrPut(card.id) { FocusRequester() }
                                    val source = card.source.substringBefore(" · ")
                                    Tile(card.title, focus, 212.dp, artwork = card.artwork, progress = card.progress,
                                        subtitle = if (title == "Continue Watching") source else null,
                                        onFocus = { previewTarget.value = card.id }) {
                                        origin = focus
                                        launch(card.packageId, card)
                                    }
                                }
                            }
                        }
                    }

                    appRow("Favorites", favorites, true)
                    rowOrder.filterNot(hiddenRows::contains).forEach { row ->
                        when (row) {
                            "Continue Watching" -> watchRows.forEach { (title, values) -> mediaRow(title, values) }
                            "Recommendations" -> mediaRow("SmartTube · Recommended", recommended)
                            "Recently used" -> appRow(row, recent.mapNotNull { id -> apps.find { it.id == id } })
                            "More apps" -> appRow(row, apps.filter {
                                it.id in listOf("com.spotify.tv.android", "com.google.android.youtube.tv") && it.id !in pins
                            })
                        }
                    }
                    }
                    }
                }
            } else if (panel == "All apps") {
                Column(Modifier.fillMaxSize().background(
                    Brush.verticalGradient(listOf(Color(0xff25232a), bg), endY = 420f)
                ).padding(horizontal = 36.dp)) {
                    Row(Modifier.fillMaxWidth().padding(top = 20.dp, bottom = 12.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                        Tile("‹  Home", modalFirst) { closePanel() }
                        Text("All apps", color = Color(0xfffaf5e9), fontSize = 32.sp, fontFamily = displayFont)
                    }
                    LazyVerticalGrid(
                        columns = GridCells.Adaptive(136.dp), state = drawerScroll,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                        verticalArrangement = Arrangement.spacedBy(13.dp),
                        contentPadding = PaddingValues(top = 6.dp, bottom = 24.dp)
                    ) {
                        items(apps, key = { it.id }) { app ->
                            val focus = homeControlFocus.getOrPut("drawer:${app.id}") { FocusRequester() }
                            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                                AppTile(app, focus, onLongPress = {
                                    drawerApp = app.id
                                    selected = app
                                    appOptionsParent = "All apps"
                                    panel = "App options"
                                }, onFocus = { drawerApp = app.id }, modifier = Modifier.fillMaxWidth()) { launch(app.id) }
                                Text(app.label, Modifier.padding(top = 7.dp), color = Color(0xffddd6cd), fontSize = 12.sp,
                                    maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                }
            } else {
                Column(Modifier.fillMaxSize().background(
                    Brush.verticalGradient(listOf(Color(0xff25232a), bg), endY = 420f)
                ).verticalScroll(rememberScrollState()).padding(horizontal = 36.dp, vertical = 20.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                        Tile("‹  Back", modalFirst) { closePanel() }
                        Text(panel, color = Color(0xfffaf5e9), fontSize = 32.sp, fontFamily = displayFont)
                    }
                    when (panel) {
                        "Edit favorites" -> apps.forEach { app ->
                            Tile(if (app.id in pins) app.label + " · Pinned" else app.label) {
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
                                    Text(app.label, color = Color(0xfffaf5e9), fontSize = 22.sp, fontWeight = FontWeight.SemiBold)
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
                                    Setting("Edit favorites", "Pin, remove, or reorder apps") { panel = "Edit favorites" }
                                    Setting("Home rows", "Choose and reorder your shelves") { panel = "Home rows" }
                                    Setting("Sources", "TV channels and Jellyfin") { panel = "Sources" }
                                    Setting("Clear recents", "Reset the recently used shelf") {
                                        recent = emptyList()
                                        store.edit().remove("recent").apply()
                                        notice("Recents cleared")
                                    }
                                }
                                SettingsGroup("System and appearance", Modifier.weight(1f)) {
                                    Setting("Home button", "Set up Screenroom for your remote") { panel = "Home button" }
                                    Setting("Clock format", if (clock24) "24-hour" else "12-hour") {
                                        clock24 = !clock24
                                        store.edit().putBoolean("clock24", clock24).apply()
                                    }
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
            Text(title, Modifier.padding(start = 4.dp, bottom = 3.dp), color = Color(0xffffdb99),
                fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
            content()
        }
    }

    @Composable
    private fun Setting(title: String, subtitle: String, action: () -> Unit) {
        var focused by remember { mutableStateOf(false) }
        val shape = RoundedCornerShape(10.dp)
        Row(Modifier.fillMaxWidth().onFocusChanged { focused = it.isFocused }.clip(shape)
            .background(if (focused) Color(0xff41382e) else Color(0xff212328))
            .border(if (focused) 2.dp else 1.dp, if (focused) Color(0xffffdb99) else Color(0x30ffffff), shape)
            .clickable(onClick = action).padding(horizontal = 15.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(title, color = Color(0xfffaf5e9), fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                Text(subtitle, color = Color(0xffd1c9bd), fontSize = 12.sp)
            }
            Text("›", Modifier.padding(start = 10.dp), color = Color(0xffffdb99), fontSize = 20.sp)
        }
    }

    @Composable
    private fun ToolbarIcon(label: String, focus: FocusRequester, grid: Boolean = false, action: () -> Unit) {
        var focused by remember { mutableStateOf(false) }
        val shape = RoundedCornerShape(50)
        val ink = if (focused) Color(0xff171510) else Color(0xfff8f1e6)
        Box(Modifier.size(38.dp).focusRequester(focus).onFocusChanged { focused = it.isFocused }
            .semantics { contentDescription = label }.clip(shape)
            .background(if (focused) Color(0xffffde9e) else Color(0x79202226))
            .border(1.dp, Color(0x55ffffff), shape).clickable(onClick = action),
            contentAlignment = Alignment.Center) {
            Canvas(Modifier.size(17.dp)) {
                if (grid) {
                    val cell = size.width * .35f
                    for (x in listOf(0f, size.width - cell)) for (y in listOf(0f, size.height - cell)) {
                        drawRoundRect(ink, Offset(x, y), Size(cell, cell), CornerRadius(1.dp.toPx()))
                    }
                } else {
                    val stroke = 1.6.dp.toPx()
                    drawCircle(ink, size.minDimension * .31f, style = androidx.compose.ui.graphics.drawscope.Stroke(stroke))
                    drawCircle(ink, size.minDimension * .11f)
                    for (tooth in 0 until 8) {
                        val angle = tooth * kotlin.math.PI / 4
                        val direction = Offset(kotlin.math.cos(angle).toFloat(), kotlin.math.sin(angle).toFloat())
                        drawLine(ink, center + direction * (size.minDimension * .32f),
                            center + direction * (size.minDimension * .48f), stroke, StrokeCap.Round)
                    }
                }
            }
        }
    }

    @Composable
    private fun AppTile(app: TvApp, focus: FocusRequester? = null, onLongPress: (() -> Unit)? = null,
        onFocus: () -> Unit = {}, modifier: Modifier = Modifier.width(136.dp), highlighted: Boolean = false,
        action: (() -> Unit)? = null) {
        var focused by remember { mutableStateOf(false) }
        val emphasis = focused || highlighted
        val scale by animateFloatAsState(if (focused) 1.045f else 1f, tween(115), label = "App focus")
        val accent = when (app.id) {
            "org.smarttube.stable", "org.smarttube.beta" -> Color(0xfffa6664)
            "com.netflix.ninja" -> Color(0xffd6263b)
            "com.crunchyroll.crunchyroid" -> Color(0xfff48737)
            "org.jellyfin.androidtv" -> Color(0xffa387f3)
            "com.stremio.one" -> Color(0xff8974ed)
            "com.amazon.amazonvideo.livingroom" -> Color(0xff56b6ef)
            "com.spotify.tv.android" -> Color(0xff56d391)
            "com.google.android.youtube.tv" -> Color(0xfff44951)
            else -> Color(0xffb4c1cc)
        }
        val drawable = remember(app.id) {
            icons.getOrPut(app.id) {
                runCatching { packageManager.getApplicationIcon(app.id) }.getOrNull()
            }
        }
        val shape = RoundedCornerShape(11.dp)
        val surface = Color(0xff181a20)
        val artworkGradient = remember(accent, emphasis) {
            Brush.linearGradient(listOf(
                lerp(surface, accent, if (emphasis) .37f else .24f),
                lerp(surface, accent, .09f),
                Color(0xff13161a)
            ))
        }
        val shapeModifier = modifier.height(68.dp).zIndex(if (focused) 1f else 0f)
            .graphicsLayer { scaleX = scale; scaleY = scale }
            .clip(shape).background(artworkGradient)
            .border(if (emphasis) 2.dp else 1.dp, if (emphasis) Color(0xffffe0a4) else Color(0x40ffffff), shape)
        val interaction = if (focus != null && action != null) {
            Modifier.focusRequester(focus).onFocusChanged { focused = it.isFocused; if (focused) onFocus() }
                .semantics { contentDescription = app.label }
                .combinedClickable(onClick = action, onLongClick = onLongPress)
        } else Modifier
        Box(shapeModifier.then(interaction), contentAlignment = Alignment.Center) {
            if (drawable != null) {
                AsyncImage(drawable, null, Modifier.size(38.dp))
            } else {
                Text(app.label, color = Color.White, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }

    @Composable
    private fun HeroBackdrop(scene: State<HeroScene>, heightFraction: Float, bg: Color, modifier: Modifier) {
        BoxWithConstraints(modifier) {
            val backdrop = scene.value.backdrop
            val art = Modifier.fillMaxWidth().height(maxHeight * heightFraction)
            if (backdrop != null) {
                Image(backdrop, null, art, contentScale = ContentScale.FillBounds)
            } else {
                Box(art.clipToBounds()) {
                    Image(painterResource(R.drawable.backdrop), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                    Box(Modifier.matchParentSize().background(Brush.verticalGradient(listOf(bg.copy(alpha = .65f), bg))))
                }
            }
        }
    }

    @Composable
    private fun HeroCopy(scene: State<HeroScene>, cream: Color, compactHero: Boolean) {
        val current = scene.value.card ?: return
        val context = if (current.played != null || current.source.endsWith("Continue Watching")) {
            "Continue watching"
        } else "Recommended"
        Text(current.source.substringBefore(" · ") + "  ·  " + context,
            color = cream, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
        val title = current.title
        val framedVideo = current.source.startsWith("SmartTube")
        val longTitle = title.length > if (framedVideo) 27 else 34
        Text(title, Modifier.fillMaxWidth(if (framedVideo) .51f else if (longTitle) .74f else .64f),
            color = Color(0xfffaf5e9), fontSize = if (longTitle) 39.sp else if (compactHero) 49.sp else 55.sp,
            fontFamily = displayFont, maxLines = if (longTitle) 2 else 1,
            letterSpacing = (-1).sp, lineHeight = if (longTitle) 38.sp else 53.sp,
            overflow = TextOverflow.Ellipsis)
        current.description?.takeIf { it.isNotBlank() }?.let {
            Text(it, Modifier.fillMaxWidth(if (framedVideo) .49f else .58f).padding(top = 2.dp),
                color = Color(0xffdedbd5), fontSize = 13.sp,
                maxLines = if (compactHero || longTitle) 1 else 2,
                overflow = TextOverflow.Ellipsis)
        }
    }

    private suspend fun loadHero(card: MediaCard?, glow: Boolean, aspect: Float, bg: Color): HeroScene {
        if (card == null) return HeroScene()
        val alternatives = card.heroArtwork.filter { it != card.artwork }.take(2)
        val candidates = alternatives + listOfNotNull(card.artwork)
        val textHeavy = card.source.startsWith("SmartTube")
        val key = BackdropKey(candidates, glow, aspect, textHeavy)
        backdrops.get(key)?.let { cached ->
            android.util.Log.d("ScreenroomArtwork", "${card.packageId} backdrop ${cached.width}x${cached.height} · cache hit")
            return HeroScene(card, cached)
        }
        val loaded = candidates.firstNotNullOfOrNull { uri ->
            val request = ImageRequest.Builder(this).data(uri)
                .size(1280, 720).precision(Precision.INEXACT).allowHardware(false).build()
            val result = withTimeoutOrNull(if (uri in alternatives) 850L else 1700L) {
                imageLoader.execute(request)
            } as? SuccessResult
            val image = (result?.drawable as? BitmapDrawable)?.bitmap
            // Some videos return a tiny placeholder at the high-resolution address.
            if (image != null && (uri !in alternatives || image.width >= 480)) uri to image else null
        } ?: return HeroScene(card)
        val (uri, bitmap) = loaded
        return withContext(Dispatchers.Default) {
            val accent = if (glow) artworkColors.get(uri) ?: run {
                val palette = Palette.from(bitmap).resizeBitmapArea(4096).maximumColorCount(12).generate()
                Color(palette.getMutedColor(palette.getVibrantColor(palette.getDominantColor(neutralAccent.toArgb()))))
                    .also { artworkColors.put(uri, it) }
            } else neutralAccent
            val art = renderBackdrop(bitmap, accent, bg, glow, aspect, textHeavy).asImageBitmap()
            backdrops.put(key, art)
            android.util.Log.d("ScreenroomArtwork",
                "${card.packageId} source ${bitmap.width}x${bitmap.height} → backdrop ${art.width}x${art.height} · " +
                    if (uri in alternatives) "alternate artwork" else "publisher artwork")
            HeroScene(card, art)
        }
    }

    private fun renderBackdrop(
        source: Bitmap, accent: Color, bg: Color, glow: Boolean, aspect: Float, textHeavy: Boolean
    ): Bitmap {
        val width = source.width.coerceIn(960, 1280)
        val height = (width * (if (glow) .67f else .41f) / aspect.coerceAtLeast(1f)).toInt().coerceAtLeast(1)
        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val canvas = BitmapCanvas(bitmap)
        if (textHeavy) {
            drawFramedVideo(canvas, source, bg, accent, glow)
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
            bg.copy(alpha = .37f).toArgb(), lerp(bg, accent, .23f).copy(alpha = .91f).toArgb(), bg.toArgb())
        else intArrayOf(0xb0101214.toInt(), 0, bg.toArgb())
        val stops = if (glow) floatArrayOf(0f, .24f, .49f, .79f, 1f) else floatArrayOf(0f, .36f, 1f)
        paint.shader = LinearGradient(0f, 0f, 0f, height.toFloat(), tones, stops, Shader.TileMode.CLAMP)
        canvas.drawPaint(paint)
        return bitmap
    }

    private fun drawFramedVideo(canvas: BitmapCanvas, source: Bitmap, bg: Color, accent: Color, glow: Boolean) {
        val width = canvas.width.toFloat()
        val height = canvas.height.toFloat()
        val headerHeight = if (glow) height * (.41f / .67f) else height
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        paint.shader = RadialGradient(width * .77f, headerHeight * .42f, width * .62f,
            intArrayOf(lerp(bg, accent, if (glow) .46f else .25f).toArgb(), bg.toArgb()),
            null, Shader.TileMode.CLAMP)
        canvas.drawPaint(paint)
        paint.shader = LinearGradient(0f, 0f, 0f, height,
            intArrayOf(0xaa101214.toInt(), 0, bg.toArgb()),
            floatArrayOf(0f, .29f, 1f), Shader.TileMode.CLAMP)
        canvas.drawPaint(paint)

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
    private fun Artwork(uri: String, modifier: Modifier, width: Int, height: Int) {
        val context = LocalContext.current
        val request = remember(context, uri, width, height) {
            ImageRequest.Builder(context).data(uri).size(width, height)
                .allowHardware(true).crossfade(false).build()
        }
        AsyncImage(request, null, modifier, contentScale = ContentScale.Crop)
    }

    @Composable
    private fun Rail(label: String, horizontalFocus: BringIntoViewSpec, reset: Int, body: androidx.compose.foundation.lazy.LazyListScope.() -> Unit) {
        Text(label, Modifier.padding(start = 34.dp, top = 13.dp, bottom = 4.dp), color = Color(0xfff5eee4),
            fontSize = 18.sp, fontWeight = FontWeight.SemiBold, letterSpacing = (-.35).sp)
        CompositionLocalProvider(LocalBringIntoViewSpec provides horizontalFocus) {
            key(reset) {
                LazyRow(contentPadding = PaddingValues(horizontal = 34.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp), content = body)
            }
        }
    }

    @Composable
    private fun Tile(label: String, focus: FocusRequester = remember { FocusRequester() }, width: Dp = Dp.Unspecified,
        artwork: String? = null, progress: Float? = null, subtitle: String? = null, onFocus: () -> Unit = {},
        longAction: (() -> Unit)? = null, keyAction: (KeyEvent) -> Boolean = { false }, action: () -> Unit) {
        var focused by remember { mutableStateOf(false) }
        val shape = RoundedCornerShape(if (width == Dp.Unspecified) 20.dp else 10.dp)
        val color = if (focused) Color(0xffffdb99) else Color.White
        Box(Modifier.then(if (width != Dp.Unspecified) Modifier.width(width) else Modifier)
            .height(if (artwork != null || subtitle != null) 116.dp else 34.dp).focusRequester(focus)
            .onFocusChanged { focused = it.isFocused; if (focused) onFocus() }
            .onPreviewKeyEvent(keyAction)
            .clip(shape)
            .background(if (focused) Color(0xff41382c) else Color(0xff1b2022))
            .border(if (focused) 2.dp else 1.dp, if (focused) Color(0xffffdb99) else Color(0x28ffffff), shape)
            .combinedClickable(onClick = action, onLongClick = longAction)) {
            if (artwork != null) {
                Artwork(artwork, Modifier.fillMaxSize(), 360, 202)
                Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color.Transparent,Color(0xf2080b11)))))
            }
            Row(Modifier.align(if (artwork == null && subtitle == null) Alignment.CenterStart else Alignment.BottomStart).padding(horizontal = 12.dp, vertical = 9.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                Column {
                    Text(label, color = color, fontSize = 14.sp, maxLines = 1,
                        fontWeight = androidx.compose.ui.text.font.FontWeight.SemiBold,
                        overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                    if (subtitle != null) Text(subtitle, color = Color(0xffe3d8ca), fontSize = 11.sp, maxLines = 1,
                        overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                }
            }
            progress?.let { fraction ->
                Box(Modifier.align(Alignment.BottomCenter).padding(horizontal = 11.dp, vertical = 3.dp)
                    .fillMaxWidth().height(2.dp).background(Color(0x44ffffff))) {
                    Box(Modifier.fillMaxWidth(fraction.coerceIn(0f, 1f)).fillMaxHeight().background(Color(0xffffdb99)))
                }
            }
        }
    }
}
