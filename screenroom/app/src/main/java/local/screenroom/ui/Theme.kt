package local.screenroom

import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex

internal val canvasColor = Color(0xff0a0d13)
internal val surfaceColor = Color(0xff181d26)
internal val primaryText = Color(0xfff1f0ee)
internal val secondaryText = Color(0xffaeb5c0)
internal val focusColor = Color(0xffe6ebf4)
internal val cardShape = RoundedCornerShape(9.dp)
internal val controlShape = RoundedCornerShape(50)
internal val mediaScrim = Brush.verticalGradient(.42f to Color.Transparent, 1f to Color(0xd8090c12))
internal val shelfGutter = 36.dp
internal const val focusDuration = 190
internal const val previewDuration = 230
internal const val immersiveBackdropHeight = .79f
internal const val reducedBackdropHeight = .49f

@Composable
internal fun Modifier.tvFocus(focused: Boolean, shape: RoundedCornerShape = cardShape,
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

internal val displayFont = FontFamily(Font(R.font.instrument_serif))
@OptIn(androidx.compose.ui.text.ExperimentalTextApi::class)
internal val interfaceFont = FontFamily(
    listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold, FontWeight.Bold).map { weight ->
        Font(R.font.manrope, weight = weight, variationSettings = FontVariation.Settings(FontVariation.weight(weight.weight)))
    }
)
internal val neutralAccent = Color(0xff687894)
