@file:OptIn(ExperimentalWasmJsInterop::class)

package cam

import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlin.js.ExperimentalWasmJsInterop
import kotlin.js.Promise

@JsFun("() => Boolean(window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke)")
private external fun jsHasTauri(): Boolean

@JsFun("() => (navigator.platform || navigator.userAgent || '').toLowerCase().includes('mac')")
private external fun jsIsMac(): Boolean

@JsFun("(cmd, payloadJson) => window.__TAURI__.core.invoke(cmd, JSON.parse(payloadJson)).then(r => typeof r === 'string' ? r : (r == null ? '' : JSON.stringify(r)))")
private external fun jsTauriInvoke(cmd: String, payloadJson: String): Promise<JsString>

@JsFun("(eventName, cb) => window.__TAURI__.event.listen(eventName, (e) => cb(typeof e.payload === 'string' ? e.payload : JSON.stringify(e.payload)))")
private external fun jsTauriListen(eventName: String, cb: (String) -> Unit): Promise<JsAny?>

@JsFun("(key, fallback) => { try { const v = window.localStorage.getItem(key); return v === null ? fallback : v === 'true'; } catch (e) { return fallback; } }")
private external fun jsGetBoolPref(key: String, fallback: Boolean): Boolean

@JsFun("(key, value) => { try { window.localStorage.setItem(key, value ? 'true' : 'false'); } catch (e) {} }")
private external fun jsSetBoolPref(key: String, value: Boolean)

@JsFun("() => { try { const Ctx = window.AudioContext || window.webkitAudioContext; if (!Ctx) return; const ctx = new Ctx(); const osc = ctx.createOscillator(); const gain = ctx.createGain(); osc.type = 'sine'; osc.frequency.value = 880; gain.gain.value = 0.08; osc.connect(gain); gain.connect(ctx.destination); osc.start(); osc.stop(ctx.currentTime + 0.14); } catch (e) {} }")
private external fun jsBeep()

private suspend fun Promise<JsString>.awaitString(): String = suspendCancellableCoroutine { cont ->
    then(
        onFulfilled = { value ->
            cont.resume(value.toString())
            null
        },
        onRejected = { err ->
            cont.resumeWithException(IllegalStateException(err.toString()))
            null
        },
    )
}

@Serializable
private data class DialogTitleReq(val title: String)

@Serializable
private data class ChooseFileReq(val title: String, val filterName: String, val extensions: List<String>)

@Serializable
private data class SaveFileReq(val title: String, val defaultName: String, val content: String)

@Serializable
private data class PathReq(val path: String)

@Serializable
private data class TextReq(val text: String)

@Serializable
private data class ThemeReq(val dark: Boolean)

class WasmTauriBridge : PlatformBridge {
    override val isTauri: Boolean get() = jsHasTauri()
    override val isMacOs: Boolean get() = jsIsMac()

    override suspend fun invoke(cmd: String, payloadJson: String): String {
        check(isTauri) { "Tauri 运行时不可用" }
        return jsTauriInvoke(cmd, payloadJson).awaitString()
    }

    override fun listen(eventName: String, onPayload: (String) -> Unit) {
        if (!isTauri) return
        jsTauriListen(eventName, onPayload)
    }

    override suspend fun chooseDirectory(title: String): String? =
        invoke("cam_choose_directory", camJson.encodeToString(DialogTitleReq(title))).ifBlank { null }

    override suspend fun chooseFile(title: String, filterName: String, extensions: List<String>): String? =
        invoke("cam_choose_file", camJson.encodeToString(ChooseFileReq(title, filterName, extensions))).ifBlank { null }

    override suspend fun saveTextFile(title: String, defaultName: String, content: String): String? =
        invoke("cam_save_text_file", camJson.encodeToString(SaveFileReq(title, defaultName, content))).ifBlank { null }

    override suspend fun openDirectory(path: String) {
        invoke("cam_open_directory", camJson.encodeToString(PathReq(path)))
    }

    override suspend fun copyToClipboard(text: String) {
        invoke("cam_copy_clipboard", camJson.encodeToString(TextReq(text)))
    }

    override fun beep() = jsBeep()

    override fun getPreference(key: String, default: Boolean): Boolean = jsGetBoolPref("cam:$key", default)

    override fun setPreference(key: String, value: Boolean) = jsSetBoolPref("cam:$key", value)

    override suspend fun applyWindowTheme(dark: Boolean) {
        if (!isTauri) return
        invoke("cam_apply_theme", camJson.encodeToString(ThemeReq(dark)))
    }

    override suspend fun closeWindow() {
        if (!isTauri) return
        invoke("cam_close_window")
    }
}
