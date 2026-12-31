package expo.modules.singlepost

import expo.modules.kotlin.Promise
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import expo.modules.kotlin.sharedobjects.SharedObject
import okhttp3.Call
import okhttp3.Callback
import okhttp3.CookieJar
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.Response
import okio.BufferedSink
import java.io.IOException
import java.util.concurrent.TimeUnit

private val client = OkHttpClient.Builder()
  .cookieJar(CookieJar.NO_COOKIES)
  .followRedirects(false)
  .followSslRedirects(false)
  .retryOnConnectionFailure(false)
  .build()

// A 503 with Retry-After: 0 can replay a regular body even with connection retries off.
internal fun singlePost(url: String, json: String, remainingMs: Int): Call {
  val deadline = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(remainingMs.toLong())
  val body = object : RequestBody() {
    private val bytes = json.toByteArray(Charsets.UTF_8)
    override fun isOneShot() = true
    override fun contentType() = "application/json".toMediaType()
    override fun contentLength() = bytes.size.toLong()
    override fun writeTo(sink: BufferedSink) {
      sink.write(bytes)
    }
  }
  val request = Request.Builder().url(url).post(body).build()
  return client.newCall(request).apply { timeout().deadlineNanoTime(deadline) }
}

class PendingPost(private val call: Call) : SharedObject() {
  fun cancel() = call.cancel()
  override fun sharedObjectDidRelease() = cancel()

  fun send(promise: Promise) {
    if (call.isCanceled() || System.nanoTime() >= call.timeout().deadlineNanoTime()) {
      promise.reject("ERR_POST_STOPPED", "Request stopped", null)
      return
    }
    call.enqueue(object : Callback {
      override fun onFailure(call: Call, e: IOException) {
        promise.reject("ERR_POST_FAILED", "Request failed", null)
      }

      override fun onResponse(call: Call, response: Response) {
        try {
          response.use {
            if (!it.isSuccessful) call.cancel()
            val body = if (it.isSuccessful) it.body?.string() else null
            promise.resolve(mapOf("status" to it.code, "body" to body))
          }
        } catch (e: IOException) {
          onFailure(call, e)
        }
      }
    })
  }
}

class SinglePostModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("SinglePost")
    Class(PendingPost::class) {
      Constructor { url: String, body: String, remainingMs: Int ->
        PendingPost(singlePost(url, body, remainingMs))
      }
      Function("cancel") { request: PendingPost -> request.cancel() }
      AsyncFunction("send") { request: PendingPost, promise: Promise -> request.send(promise) }
    }
  }
}
