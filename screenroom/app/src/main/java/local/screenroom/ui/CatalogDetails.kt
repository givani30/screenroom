package local.screenroom

import android.graphics.drawable.Drawable
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.tv.material3.Text
import coil.compose.AsyncImage
import java.util.Locale

@Composable
internal fun CatalogDetailsScreen(
    entry: CatalogEntry,
    tmdb: TmdbClient,
    backFocus: FocusRequester,
    onBack: () -> Unit,
    stremioIcon: Drawable?,
    openStremio: ((Uri) -> Unit)?
) {
    val details by produceState<CatalogDetailsData?>(null, entry.type, entry.id) {
        value = tmdb.details(entry)
    }
    val metadata = listOfNotNull(
        entry.releaseYear?.toString(),
        details?.runtimeMinutes?.let { minutes ->
            when {
                details?.lastEpisodeRuntime == true -> "$minutes min (latest episode)"
                entry.type == "tv" -> "$minutes min per episode"
                minutes < 60 -> "$minutes min"
                minutes % 60 == 0 -> "${minutes / 60}h"
                else -> "${minutes / 60}h ${minutes % 60}m"
            }
        },
        details?.genres?.take(3)?.joinToString(", ")?.takeIf(String::isNotEmpty),
        entry.rating?.let { String.format(Locale.getDefault(), "TMDB %.1f/10", it) }
    )

    BoxWithConstraints(Modifier.fillMaxSize().background(canvasColor)) {
        val compact = maxHeight < 450.dp
        val poster = entry.poster?.takeIf { maxWidth >= 740.dp && maxHeight >= 390.dp }
        val posterWidth = (maxHeight * .42f).coerceIn(145.dp, 230.dp)
        val topInset = if (compact) 18.dp else 25.dp
        val backdropFallback = painterResource(R.drawable.backdrop)
        AsyncImage(entry.backdrop, null, Modifier.matchParentSize().drawWithCache {
            val horizontal = Brush.horizontalGradient(
                0f to canvasColor.copy(alpha = .98f),
                .44f to canvasColor.copy(alpha = .82f),
                .75f to canvasColor.copy(alpha = .17f),
                1f to canvasColor.copy(alpha = .28f)
            )
            val vertical = Brush.verticalGradient(
                0f to canvasColor.copy(alpha = .36f),
                .35f to Color.Transparent,
                .63f to canvasColor.copy(alpha = .22f),
                1f to canvasColor
            )
            onDrawWithContent {
                drawContent()
                drawRect(horizontal)
                drawRect(vertical)
            }
        }, placeholder = backdropFallback, error = backdropFallback, fallback = backdropFallback,
            contentScale = ContentScale.Crop)

        Column(Modifier.fillMaxSize().padding(horizontal = shelfGutter).padding(top = topInset)) {
            DetailsButton("‹  Back", Modifier.focusRequester(backFocus), action = onBack)

            Box(Modifier.weight(1f).fillMaxWidth()) {
                Column(
                    Modifier.fillMaxSize().verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.Center
                ) {
                    Row(
                        Modifier.fillMaxWidth().padding(top = 18.dp, bottom = 30.dp),
                        horizontalArrangement = Arrangement.spacedBy(32.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                            val titleSize = if (compact) 48.sp else 62.sp
                            Text(entry.title, color = primaryText, fontSize = titleSize, lineHeight = titleSize,
                                fontFamily = displayFont, letterSpacing = (-1).sp)
                            if (metadata.isNotEmpty()) {
                                Text(metadata.joinToString("  ·  "), color = secondaryText,
                                    fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.Medium)
                            }
                            entry.overview?.let {
                                Text(it, Modifier.widthIn(max = 510.dp), color = primaryText,
                                    fontSize = 17.sp, lineHeight = 25.sp)
                            }
                            val imdbId = details?.imdbId
                            if (openStremio != null && imdbId != null) {
                                DetailsButton("Open in Stremio", Modifier.padding(top = 6.dp),
                                    primary = true, icon = stremioIcon) {
                                    val path = if (entry.type == "movie") "movie/$imdbId/$imdbId" else "series/$imdbId"
                                    openStremio(Uri.parse("stremio:///detail/$path"))
                                }
                            }
                        }
                        if (poster != null) {
                            AsyncImage(poster, null, Modifier.width(posterWidth).aspectRatio(2f / 3f)
                                .clip(cardShape), contentScale = ContentScale.Crop)
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun DetailsButton(
    label: String,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
    icon: Drawable? = null,
    action: () -> Unit
) {
    var focused by remember { mutableStateOf(false) }
    val foreground = if (primary) canvasColor else primaryText
    Row(
        modifier.onFocusChanged { focused = it.isFocused }
            .tvFocus(focused, controlShape)
            .background(if (primary) primaryText else surfaceColor.copy(alpha = .82f))
            .border(1.dp, focusColor.copy(alpha = if (focused && primary) .8f else .24f), controlShape)
            .clickable(role = Role.Button, onClick = action)
            .heightIn(min = if (primary) 50.dp else 42.dp)
            .padding(horizontal = if (primary) 18.dp else 15.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        if (icon != null) AsyncImage(icon, null, Modifier.size(26.dp))
        else if (primary) Text("▶", color = foreground, fontSize = 16.sp)
        Text(label, color = foreground, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    }
}
