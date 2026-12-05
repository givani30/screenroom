package local.screenroom

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.Image
import androidx.compose.ui.res.painterResource
import androidx.tv.material3.Button
import androidx.tv.material3.Text
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

@Composable
fun SourceFields(feeds: MediaRepository, refresh: () -> Unit) {
    var server by remember { mutableStateOf(feeds.read("jellyfin")) }
    var message by remember { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    var pairing by remember { mutableStateOf(false) }

    Text("Jellyfin HTTPS server", color = Color.White)
    BasicTextField(
        value = server,
        onValueChange = { server = it },
        modifier = Modifier.width(420.dp).background(Color(0xff252a32)).padding(12.dp),
        singleLine = true,
        textStyle = TextStyle(color = Color.White),
        cursorBrush = SolidColor(Color.White)
    )
    Button(onClick = {
        scope.launch {
            pairing = true
            message = "Connecting to Jellyfin"
            try {
                feeds.connectJellyfin(server.trim()) { message = "Authorize Quick Connect code $it in Jellyfin" }
                message = "Jellyfin connected"
                refresh()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                message = "Quick Connect unavailable or expired"
            } finally { pairing = false }
        }
    }, enabled = !pairing) { Text("Jellyfin Quick Connect") }
    Button(onClick = { feeds.saveSecret("jellyToken", ""); refresh() }) { Text("Disconnect Jellyfin") }
    if (message.isNotBlank()) Text(message, color = Color.White)
}


@Composable
fun ArtworkCredits() {
    Image(painterResource(R.drawable.tmdb_logo), "The Movie Database", Modifier.size(72.dp, 52.dp))
    Text("This product uses the TMDB API but is not endorsed or certified by TMDB.",
        modifier = Modifier.widthIn(max = 540.dp), color = secondaryText)
    Text("Digital availability data from JustWatch.", color = secondaryText)
}
