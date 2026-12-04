package local.screenroom

import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Text

@Composable
internal fun HeroBackdrop(scene: State<HeroScene>, heightFraction: Float, bg: Color, modifier: Modifier) {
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
internal fun HeroCopy(card: MediaCard?, compactHero: Boolean, tightHero: Boolean) {
    val title = card?.title ?: return
    val fontSize = if (tightHero) 27.sp else if (compactHero) 36.sp else 44.sp
    Text(title, Modifier.fillMaxWidth(.50f),
        color = primaryText, fontSize = fontSize, fontFamily = displayFont,
        maxLines = if (tightHero) 1 else 2, letterSpacing = (-.6).sp,
        lineHeight = fontSize, overflow = TextOverflow.Ellipsis)
}
