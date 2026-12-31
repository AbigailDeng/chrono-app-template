package expo.modules.singlepost

import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test
import java.io.IOException
import java.net.InetAddress

class SinglePostTest {
  @Test
  fun doesNotFollowRedirectsOrRetryWrites() {
    for (status in listOf(307, 308, 408, 503)) {
      MockWebServer().use { server ->
        server.start(InetAddress.getByName("127.0.0.1"), 0)
        val error = MockResponse().setResponseCode(status)
        if (status == 307 || status == 308) error.setHeader("Location", server.url("/target"))
        if (status == 503) error.setHeader("Retry-After", "0")
        server.enqueue(error)
        server.enqueue(MockResponse().setBody("42"))
        val body = """{"count":1}"""
        singlePost(server.url("/write").toString(), body, 5000).execute().use {
          assertEquals(status, it.code)
        }
        assertEquals(1, server.requestCount)
        val request = server.takeRequest()
        assertEquals("POST", request.method)
        assertEquals("/write", request.path)
        assertEquals(body, request.body.readUtf8())
      }
    }
  }

  @Test
  fun cancellationBeforeSendKeepsTheRequestLocal() {
    MockWebServer().use { server ->
      server.start(InetAddress.getByName("127.0.0.1"), 0)
      server.enqueue(MockResponse().setBody("42"))
      val call = singlePost(server.url("/write").toString(), "1", 5000)
      call.cancel()
      assertThrows(IOException::class.java) { call.execute().close() }
      assertEquals(0, server.requestCount)
    }
  }
}
