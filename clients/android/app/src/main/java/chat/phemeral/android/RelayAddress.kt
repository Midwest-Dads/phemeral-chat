package chat.phemeral.android

import java.net.URI
import java.util.Locale

internal data class RelayAddress(val endpoint: URI, val origin: String) {
    companion object {
        fun parse(value: String, testMode: Boolean): RelayAddress {
            require(value.length in 1..512 && value.all { it.code in 0x21..0x7e }) { "Relay endpoint invalid" }
            val uri = URI(value)
            require(uri.scheme == "wss" && uri.rawUserInfo == null && uri.rawQuery == null && uri.rawFragment == null) {
                "Relay requires WSS without credentials, query or fragment"
            }
            val host = requireNotNull(uri.host) { "Relay hostname invalid" }
            require(host == host.lowercase(Locale.ROOT) && !host.endsWith('.') &&
                host.matches(Regex("[a-z0-9](?:[a-z0-9.-]*[a-z0-9])?"))) { "Relay hostname invalid" }
            require(uri.port == -1 || uri.port in 1..65535) { "Relay port invalid" }
            require(uri.rawPath == "/v0/ws") { "Unsupported relay protocol endpoint" }
            if (testMode) require(host != "relay.phemeralchat.com" && !host.endsWith(".phemeralchat.com")) {
                "Production service is forbidden in development/tests"
            }
            val origin = "wss://$host" + if (uri.port == -1 || uri.port == 443) "" else ":${uri.port}"
            require(value == "$origin/v0/ws") { "Relay endpoint must be canonical" }
            return RelayAddress(uri, origin)
        }
    }
}
