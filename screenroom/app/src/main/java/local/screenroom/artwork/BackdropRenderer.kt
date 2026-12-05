package local.screenroom

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas as BitmapCanvas
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.drawable.BitmapDrawable
import android.util.LruCache
import androidx.compose.ui.graphics.*
import androidx.palette.graphics.Palette
import coil.imageLoader
import coil.request.ImageRequest
import coil.request.SuccessResult
import coil.size.Precision
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

internal data class HeroScene(
    val card: MediaCard? = null,
    val backdrop: ImageBitmap? = null,
    val needsCatalogBackdrop: Boolean = false
)

private data class RenderedBackdrop(val image: ImageBitmap, val wide: Boolean)

private data class BackdropKey(val artwork: List<String>, val immersive: Boolean, val aspect: Float,
    val textHeavy: Boolean, val stremio: Boolean, val ambientFallback: Boolean)

internal class BackdropRenderer(private val context: Context) {
    private val artworkColors = LruCache<String, Color>(24)
    private val backdrops = object : LruCache<BackdropKey, RenderedBackdrop>(16 * 1024 * 1024) {
        override fun sizeOf(key: BackdropKey, value: RenderedBackdrop): Int = value.image.width * value.image.height * 4
    }

    suspend fun loadHero(card: MediaCard?, glow: Boolean, aspect: Float, bg: Color,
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
            val request = ImageRequest.Builder(context).data(uri)
                .size(1280, 720).precision(Precision.INEXACT).allowHardware(false).build()
            val timeout = when {
                catalogArtwork != null -> 2500L
                uri in alternatives -> 850L
                else -> 1700L
            }
            val result = withTimeoutOrNull(timeout) {
                context.imageLoader.execute(request)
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
            ensureActive()
            val art = renderBackdrop(bitmap, accent, bg, glow, aspect, framed, ambientOnly).asImageBitmap()
            ensureActive()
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
}
