package chat.phemeral.android

import android.annotation.SuppressLint
import android.net.http.X509TrustManagerExtensions
import java.net.Socket
import java.security.KeyStore
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLEngine
import javax.net.ssl.SSLSocket
import javax.net.ssl.SSLSocketFactory
import javax.net.ssl.TrustManagerFactory
import javax.net.ssl.X509ExtendedTrustManager

/** Platform PKIX + hostname validation remain mandatory; this only adds explicit known-key rejection. */
internal object TlsPolicy {
    // SPKI SHA-256 hashes from OkHttp parent-4.12.1 CertificateBlocklist (Apache-2.0),
    // CVE-2026-111943. These are public certificate-key hashes, not application credentials.
    private val blocked = setOf(
        "43bffa19d6ef651451f6841e019931e96f6f2eaeff28ab4b6f1ce4576de2717b",
        "49dd353dc2b919a3770645117d0e60c16115e7d1bc259eefe734b00ea434fe5f",
        "5c0660a2b164910d8ff589c18e14552e9e0ec237dcefe2cb736d41a4811f81a0",
        "63ecefee431d49523bc1136c4e72d0206a477086caf606cd5cf025686c109cf8",
        "92c063d67e8f14db71d288e11266ffdaf69cbf115f7bab14f3bc2f68d25e0e30",
        "e0254c7fcdc265e2f0f8a428dabb75ab4ae039b4872d62f5ee57f0877d5a8a41",
        "ebed6475c2c2d80fcb199f3fe8dd6e6b3ce60b77eb15d4e42c3dec0c6f5b5105",
        "ec4ffa1ad0ac88081314b7aaffef6a91f97cd57291bb5ba686c5415f5eb4f6b6",
    )

    fun socketFactory(): SSLSocketFactory {
        val factory = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm())
        factory.init(null as KeyStore?)
        val platform = factory.trustManagers.filterIsInstance<X509ExtendedTrustManager>().single()
        val extensions = X509TrustManagerExtensions(platform)
        return SSLContext.getInstance("TLS").apply {
            init(null, arrayOf(GuardedTrustManager(platform) { chain, auth, host ->
                extensions.checkServerTrusted(chain, auth, host).toTypedArray()
            }), null)
        }.socketFactory
    }

    internal fun rejectBlocked(chain: Array<X509Certificate>) {
        for (certificate in chain) {
            val digest = MessageDigest.getInstance("SHA-256").digest(certificate.publicKey.encoded)
            val hex = digest.joinToString("") { "%02x".format(it.toInt() and 255) }
            if (hex in blocked) throw CertificateException("Certificate key is blocked")
        }
    }

    // Narrow lint exception: all contextual checks delegate to Android PKIX/hostname validation;
    // we can ONLY reject additional keys, never accept an otherwise invalid chain. Unit-tested.
    @SuppressLint("CustomX509TrustManager")
    internal class GuardedTrustManager(
        private val platform: X509ExtendedTrustManager,
        private val validatedChain: (Array<X509Certificate>, String, String) -> Array<X509Certificate>,
    ) : X509ExtendedTrustManager() {
        override fun getAcceptedIssuers(): Array<X509Certificate> = platform.acceptedIssuers
        override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) = platform.checkClientTrusted(chain, authType)
        override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String, socket: Socket) = platform.checkClientTrusted(chain, authType, socket)
        override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String, engine: SSLEngine) = platform.checkClientTrusted(chain, authType, engine)
        override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
            // A context-less call cannot establish the intended TLS hostname. Fail closed.
            throw CertificateException("TLS peer context required")
        }
        override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String, socket: Socket) {
            platform.checkServerTrusted(chain, authType, socket)
            val host = (socket as? SSLSocket)?.handshakeSession?.peerHost
                ?: throw CertificateException("TLS peer context unavailable")
            rejectBlocked(chain)
            // Inspect the validated/built chain too, including any cached intermediate certificates.
            rejectBlocked(validatedChain(chain, authType, host))
        }
        override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String, engine: SSLEngine) {
            platform.checkServerTrusted(chain, authType, engine)
            val host = engine.peerHost ?: throw CertificateException("TLS peer context unavailable")
            rejectBlocked(chain)
            rejectBlocked(validatedChain(chain, authType, host))
        }
    }
}
