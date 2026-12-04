package local.screenroom

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Text
import coil.compose.AsyncImage
import coil.request.ImageRequest

@Composable
internal fun MediaTile(card: MediaCard, focus: FocusRequester, source: String?, catalogArtwork: String?,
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
        var upgraded by remember(catalogArtwork) { mutableStateOf(false) }
        if (!upgraded) Artwork(artwork, Modifier.fillMaxSize())
        if (catalogArtwork != null) key(catalogArtwork) {
            val context = LocalContext.current
            val request = remember(context, catalogArtwork) {
                ImageRequest.Builder(context).data(catalogArtwork).size(400, 225)
                    .allowHardware(true).crossfade(false).build()
            }
            AsyncImage(request, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop,
                onSuccess = { upgraded = true })
        }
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
internal fun MediaTitle(title: String) {
    Text(title, color = primaryText, fontSize = 14.sp, fontWeight = FontWeight.SemiBold,
        maxLines = 1, overflow = TextOverflow.Ellipsis)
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
