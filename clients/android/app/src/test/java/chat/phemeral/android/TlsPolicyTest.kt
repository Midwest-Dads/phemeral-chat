package chat.phemeral.android

import android.annotation.SuppressLint
import java.net.Socket
import java.security.KeyStore
import java.security.cert.CertificateException
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLEngine
import javax.net.ssl.TrustManagerFactory
import javax.net.ssl.X509ExtendedTrustManager
import org.junit.Assert.*
import org.junit.Test

class TlsPolicyTest {
    // Public certificate only; no private key copied. Fixture provenance (Apache-2.0):
    // https://github.com/lysine-dev/okhttp/blob/parent-4.12.1/okhttp/src/test/java/okhttp3/CompromisedIntermediateTest.kt
    private fun compromised(): X509Certificate = checkNotNull(javaClass.getResourceAsStream("/compromised-intermediate.pem")).use {
        CertificateFactory.getInstance("X.509").generateCertificate(it) as X509Certificate
    }
    private fun platform(): X509ExtendedTrustManager = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm()).apply {
        init(null as KeyStore?)
    }.trustManagers.filterIsInstance<X509ExtendedTrustManager>().single()

    @Test fun rejectsKnownCompromisedPublicKey() {
        assertThrows(CertificateException::class.java) { TlsPolicy.rejectBlocked(arrayOf(compromised())) }
    }
    @Test fun contextualValidationIsNeverSkippedAndBuiltChainIsChecked() {
        val engine = SSLContext.getDefault().createSSLEngine("test.invalid", 443)
        val stub = RecordingTrustManager()
        val ordinary = arrayOf(platform().acceptedIssuers.first())
        var builtHost = ""
        val guarded = TlsPolicy.GuardedTrustManager(stub) { chain, auth, host ->
            assertSame(ordinary, chain)
            assertEquals("RSA", auth)
            builtHost = host
            arrayOf(compromised()) // A cached intermediate not present in the caller's original chain.
        }
        assertThrows(CertificateException::class.java) { guarded.checkServerTrusted(ordinary, "RSA", engine) }
        assertEquals(1, stub.serverCalls)
        assertSame(engine, stub.lastEngine)
        assertEquals("test.invalid", builtHost)
        stub.reject = true
        builtHost = ""
        assertThrows(CertificateException::class.java) { guarded.checkServerTrusted(ordinary, "RSA", engine) }
        assertEquals("", builtHost) // Never reaches extra policy after a platform rejection.
    }
    @Test fun contextlessCallsFailClosedAndPlatformRejectsUntrustedPeer() {
        val ordinary = arrayOf(platform().acceptedIssuers.first())
        val stub = RecordingTrustManager()
        val guarded = TlsPolicy.GuardedTrustManager(stub) { chain, _, _ -> chain }
        assertThrows(CertificateException::class.java) { guarded.checkServerTrusted(ordinary, "RSA") }
        assertEquals(0, stub.serverCalls)
        val real = TlsPolicy.GuardedTrustManager(platform()) { chain, _, _ -> chain }
        assertThrows(CertificateException::class.java) {
            real.checkServerTrusted(arrayOf(compromised()), "EC", SSLContext.getDefault().createSSLEngine("wrong.invalid", 443))
        }
    }

    @SuppressLint("CustomX509TrustManager") // Deliberately fake unit-test dependency, never an application trust manager.
    private class RecordingTrustManager : X509ExtendedTrustManager() {
        var reject = false
        var serverCalls = 0
        var lastEngine: SSLEngine? = null
        override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
        override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) = Unit
        override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String, socket: Socket) = Unit
        override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String, engine: SSLEngine) = Unit
        override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) { serverCalls++; if (reject) throw CertificateException() }
        override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String, socket: Socket) { serverCalls++; if (reject) throw CertificateException() }
        override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String, engine: SSLEngine) {
            serverCalls++
            lastEngine = engine
            if (reject) throw CertificateException()
        }
    }
}
