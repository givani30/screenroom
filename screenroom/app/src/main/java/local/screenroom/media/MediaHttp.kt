package local.screenroom

import kotlinx.coroutines.suspendCancellableCoroutine
import okhttp3.Call
import okhttp3.Callback
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import org.json.JSONObject
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

private val mediaHttp = OkHttpClient.Builder()
    .followRedirects(false)
    .callTimeout(6, TimeUnit.SECONDS)
    .build()

private val catalogHttp = mediaHttp.newBuilder().callTimeout(2500, TimeUnit.MILLISECONDS).build()

internal class HttpStatus(val code: Int) : IOException("HTTP $code")

internal suspend fun request(address: String, headers: Map<String, String> = emptyMap(),
    post: JSONObject? = null, catalog: Boolean = false): String {
    val request = Request.Builder().url(address).apply {
        headers.forEach { (name, value) -> header(name, value) }
        post?.let { post(it.toString().toRequestBody("application/json".toMediaType())) }
    }.build()
    require(request.url.isHttps && request.url.username.isEmpty() && request.url.password.isEmpty())

    return suspendCancellableCoroutine { continuation ->
        val call = (if (catalog) catalogHttp else mediaHttp).newCall(request)
        continuation.invokeOnCancellation { call.cancel() }
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, e: IOException) {
                continuation.resumeWithException(e)
            }

            override fun onResponse(call: Call, response: Response) {
                val body = try {
                    response.use {
                        if (!it.isSuccessful) throw HttpStatus(it.code)
                        it.body?.string().orEmpty()
                    }
                } catch (e: IOException) {
                    continuation.resumeWithException(e)
                    return
                }
                continuation.resume(body)
            }
        })
    }
}
