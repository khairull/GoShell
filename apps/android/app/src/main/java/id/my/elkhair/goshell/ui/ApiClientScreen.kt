package id.my.elkhair.goshell.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import uniffi.goshell_core.Vault
import java.net.HttpURLConnection
import java.net.URL
import java.util.UUID

private data class ApiReq(
    val id: String,
    val name: String,
    val collection: String,
    val method: String,
    val url: String,
    val headersText: String,
    val bodyText: String,
    val authKind: String,
    val authToken: String,
)

private data class ApiEnv(val id: String, val name: String, val vars: Map<String, String>)

private data class ApiResp(val code: Int, val reason: String, val elapsedMs: Long, val body: String, val error: String? = null)

private fun parseStore(raw: String?): Triple<List<ApiReq>, List<ApiEnv>, String?> {
    if (raw.isNullOrBlank()) return Triple(emptyList(), emptyList(), null)
    return runCatching {
        val root = JSONObject(raw)
        val reqs = mutableListOf<ApiReq>()
        val rArr = root.optJSONArray("Requests") ?: root.optJSONArray("requests") ?: JSONArray()
        for (i in 0 until rArr.length()) {
            val o = rArr.optJSONObject(i) ?: continue
            val hArr = o.optJSONArray("Headers") ?: o.optJSONArray("headers") ?: JSONArray()
            val hLines = buildList {
                for (j in 0 until hArr.length()) {
                    val kv = hArr.optJSONObject(j) ?: continue
                    if (!kv.optBoolean("Enabled", kv.optBoolean("enabled", true))) continue
                    val k = kv.optString("Key", kv.optString("key", "")).trim()
                    val v = kv.optString("Value", kv.optString("value", ""))
                    if (k.isNotEmpty()) add("$k: $v")
                }
            }
            reqs += ApiReq(
                id = o.optString("Id", o.optString("id", UUID.randomUUID().toString())),
                name = o.optString("Name", o.optString("name", "Request")),
                collection = o.optString("Collection", o.optString("collection", "Umum")),
                method = o.optString("Method", o.optString("method", "GET")).uppercase(),
                url = o.optString("Url", o.optString("url", "https://")),
                headersText = hLines.joinToString("\n"),
                bodyText = o.optString("BodyText", o.optString("bodyText", "")),
                authKind = o.optString("AuthKind", o.optString("authKind", "none")),
                authToken = o.optString("AuthToken", o.optString("authToken", "")),
            )
        }
        val envs = mutableListOf<ApiEnv>()
        val eArr = root.optJSONArray("Environments") ?: root.optJSONArray("environments") ?: JSONArray()
        for (i in 0 until eArr.length()) {
            val o = eArr.optJSONObject(i) ?: continue
            val vMap = linkedMapOf<String, String>()
            val vArr = o.optJSONArray("Variables") ?: o.optJSONArray("variables") ?: JSONArray()
            for (j in 0 until vArr.length()) {
                val kv = vArr.optJSONObject(j) ?: continue
                if (!kv.optBoolean("Enabled", kv.optBoolean("enabled", true))) continue
                val k = kv.optString("Key", kv.optString("key", "")).trim()
                if (k.isNotEmpty()) vMap[k] = kv.optString("Value", kv.optString("value", ""))
            }
            envs += ApiEnv(
                id = o.optString("Id", o.optString("id", UUID.randomUUID().toString())),
                name = o.optString("Name", o.optString("name", "Default")),
                vars = vMap,
            )
        }
        val activeEnv = root.optString("ActiveEnvId", root.optString("activeEnvId", "")).ifBlank { null }
        Triple(reqs, envs, activeEnv)
    }.getOrDefault(Triple(emptyList(), emptyList(), null))
}

private fun substituteVars(input: String, vars: Map<String, String>): String {
    if (vars.isEmpty() || !input.contains("{{")) return input
    var out = input
    vars.forEach { (k, v) -> out = out.replace("{{$k}}", v) }
    return out
}

private fun prettyBody(raw: String): String {
    val t = raw.trim()
    return runCatching {
        when {
            t.startsWith("{") -> JSONObject(t).toString(2)
            t.startsWith("[") -> JSONArray(t).toString(2)
            else -> raw
        }
    }.getOrDefault(raw)
}

/**
 * API Client ringan (kompatibel dengan koleksi & environment `api_store_json` GoShell Desktop).
 * - HP: 1 panel (koleksi → editor & runner).
 * - Tablet Landscape (>= 840dp): 2 panel (daftar koleksi kiri, runner + response kanan).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ApiClientScreen(vault: Vault, onChanged: () -> Unit, onBack: () -> Unit) {
    val wide = LocalConfiguration.current.screenWidthDp >= 840
    val scope = rememberCoroutineScope()
    val parsed = remember { parseStore(vault.apiStore()) }
    var requests by remember { mutableStateOf(parsed.first) }
    val envs = remember { parsed.second }
    var activeEnvId by remember { mutableStateOf(parsed.third ?: envs.firstOrNull()?.id) }
    var selectedId by remember { mutableStateOf<String?>(if (wide) parsed.first.firstOrNull()?.id else null) }

    // Editor state
    var name by remember { mutableStateOf("Request baru") }
    var method by remember { mutableStateOf("GET") }
    var url by remember { mutableStateOf("https://") }
    var headersText by remember { mutableStateOf("") }
    var bodyText by remember { mutableStateOf("") }
    var authKind by remember { mutableStateOf("none") }
    var authToken by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var resp by remember { mutableStateOf<ApiResp?>(null) }

    fun loadReq(r: ApiReq) {
        selectedId = r.id
        name = r.name
        method = r.method
        url = r.url
        headersText = r.headersText
        bodyText = r.bodyText
        authKind = r.authKind
        authToken = r.authToken
        resp = null
    }

    LaunchedEffect(Unit) {
        if (wide) parsed.first.firstOrNull()?.let { loadReq(it) }
    }

    BackHandler {
        if (!wide && selectedId != null) selectedId = null else onBack()
    }

    fun send() {
        val envVars = envs.firstOrNull { it.id == activeEnvId }?.vars ?: emptyMap()
        val finalUrl = substituteVars(url.trim(), envVars)
        val finalHeaders = substituteVars(headersText, envVars)
        val finalBody = substituteVars(bodyText, envVars)
        val finalToken = substituteVars(authToken, envVars)
        busy = true; resp = null
        scope.launch {
            resp = withContext(Dispatchers.IO) {
                val t0 = System.currentTimeMillis()
                try {
                    val conn = (URL(finalUrl).openConnection() as HttpURLConnection).apply {
                        requestMethod = method
                        connectTimeout = 15_000
                        readTimeout = 30_000
                        instanceFollowRedirects = true
                        setRequestProperty("User-Agent", "GoShell-Android/1.1")
                        if (authKind.equals("bearer", true) && finalToken.isNotBlank()) {
                            setRequestProperty("Authorization", "Bearer $finalToken")
                        }
                        finalHeaders.lines().forEach { line ->
                            val idx = line.indexOf(':')
                            if (idx > 0) {
                                val k = line.substring(0, idx).trim()
                                val v = line.substring(idx + 1).trim()
                                if (k.isNotEmpty()) setRequestProperty(k, v)
                            }
                        }
                        if (method in listOf("POST", "PUT", "PATCH") && finalBody.isNotEmpty()) {
                            doOutput = true
                            if (getRequestProperty("Content-Type") == null) setRequestProperty("Content-Type", "application/json")
                            outputStream.use { it.write(finalBody.toByteArray(Charsets.UTF_8)) }
                        }
                    }
                    val code = conn.responseCode
                    val reason = conn.responseMessage ?: ""
                    val stream = if (code in 200..399) conn.inputStream else conn.errorStream
                    val raw = stream?.bufferedReader()?.use { it.readText() } ?: ""
                    ApiResp(code, reason, System.currentTimeMillis() - t0, prettyBody(raw))
                } catch (e: Exception) {
                    ApiResp(0, "Error", System.currentTimeMillis() - t0, "", e.message ?: e.javaClass.simpleName)
                }
            }
            busy = false
        }
    }

    val listPane: @Composable (Modifier) -> Unit = { mod ->
        Column(mod.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Koleksi (${requests.size})", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                FilledTonalButton(onClick = {
                    val r = ApiReq(UUID.randomUUID().toString(), "Request baru", "Umum", "GET", "https://", "", "", "none", "")
                    requests = requests + r
                    loadReq(r)
                }) { Icon(Icons.Rounded.Add, null, modifier = Modifier.size(18.dp)); Spacer(Modifier.width(4.dp)); Text("Baru") }
            }
            if (envs.isNotEmpty()) {
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    envs.forEach { e ->
                        FilterChip(selected = e.id == activeEnvId, onClick = { activeEnvId = e.id }, label = { Text(e.name, fontSize = 12.sp) })
                    }
                }
            }
            if (requests.isEmpty()) {
                EmptyState(Icons.Rounded.Api, "Belum ada koleksi API", "Buat request baru di sini, atau sinkronkan koleksi dari GoShell Desktop.")
            } else {
                LazyColumn(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    items(requests, key = { it.id }) { r ->
                        val active = r.id == selectedId
                        ElevatedCard(
                            modifier = Modifier.fillMaxWidth().clickable { loadReq(r) },
                            colors = CardDefaults.elevatedCardColors(
                                containerColor = if (active) MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.45f) else MaterialTheme.colorScheme.surfaceContainerHigh,
                            ),
                        ) {
                            Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
                                Text(
                                    r.method,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 12.sp,
                                    color = when (r.method) {
                                        "GET" -> Brand.Success
                                        "POST" -> Brand.Warning
                                        "DELETE" -> Brand.Danger
                                        else -> Brand.VioletLight
                                    },
                                    modifier = Modifier.width(54.dp),
                                )
                                Column(Modifier.weight(1f)) {
                                    Text(r.name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    Text("${r.collection} · ${r.url}", style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    val runnerPane: @Composable (Modifier) -> Unit = { mod ->
        Column(mod.padding(12.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.horizontalScroll(rememberScrollState()).weight(1f), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    listOf("GET", "POST", "PUT", "PATCH", "DELETE").forEach { m ->
                        FilterChip(selected = method == m, onClick = { method = m }, label = { Text(m, fontSize = 12.sp) })
                    }
                }
                Button(enabled = !busy && url.isNotBlank(), onClick = { send() }) {
                    if (busy) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onPrimary)
                    else Icon(Icons.Rounded.Send, null, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(6.dp)); Text("Kirim")
                }
            }
            Field(url, { url = it }, "URL (mendukung {{variabel}})")
            Field(headersText, { headersText = it }, "Headers (Key: Value per baris)", singleLine = false)
            if (method in listOf("POST", "PUT", "PATCH")) {
                Field(bodyText, { bodyText = it }, "Body (JSON / teks)", singleLine = false)
            }
            resp?.let { r ->
                HorizontalDivider(Modifier.padding(vertical = 4.dp))
                val ok = r.error == null && r.code in 200..299
                Text(
                    if (r.error != null) "Gagal: ${r.error} (${r.elapsedMs} ms)"
                    else "HTTP ${r.code} ${r.reason} · ${r.elapsedMs} ms · ${r.body.length} karakter",
                    style = MaterialTheme.typography.titleSmall,
                    color = if (ok) Brand.Success else MaterialTheme.colorScheme.error,
                )
                if (r.body.isNotEmpty()) {
                    Surface(
                        color = MaterialTheme.colorScheme.surfaceContainerLowest,
                        shape = MaterialTheme.shapes.medium,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(
                            r.body.take(32_000),
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                            modifier = Modifier.padding(12.dp).horizontalScroll(rememberScrollState()),
                        )
                    }
                }
            }
        }
    }

    Scaffold(topBar = {
        TopAppBar(
            title = { Text(if (!wide && selectedId != null) name else "API Client") },
            navigationIcon = {
                BackButton { if (!wide && selectedId != null) selectedId = null else onBack() }
            },
            actions = { id.my.elkhair.goshell.shots.ShotButton("API Client") },
        )
    }) { pad ->
        if (wide) {
            Row(Modifier.padding(pad).fillMaxSize()) {
                listPane(Modifier.weight(0.38f).fillMaxHeight())
                VerticalDivider()
                runnerPane(Modifier.weight(0.62f).fillMaxHeight())
            }
        } else if (selectedId != null) {
            runnerPane(Modifier.padding(pad).fillMaxSize())
        } else {
            listPane(Modifier.padding(pad).fillMaxSize())
        }
    }
}
