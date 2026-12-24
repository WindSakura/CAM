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

@JsFun("""(cmd, payloadJson) => window.__TAURI__.core.invoke(cmd, JSON.parse(payloadJson)).then(r => {
    if (r instanceof ArrayBuffer || ArrayBuffer.isView(r)) return new TextDecoder().decode(r);
    if (Array.isArray(r)) return new TextDecoder().decode(Uint8Array.from(r));
    return typeof r === 'string' ? r : (r == null ? '' : JSON.stringify(r));
})""")
private external fun jsTauriInvoke(cmd: String, payloadJson: String): Promise<JsString>

@JsFun("(eventName, cb) => window.__TAURI__.event.listen(eventName, (e) => cb(typeof e.payload === 'string' ? e.payload : JSON.stringify(e.payload)))")
private external fun jsTauriListen(eventName: String, cb: (String) -> Unit): Promise<JsAny>

@JsFun("(unlisten) => { Promise.resolve(unlisten()).catch(() => {}); }")
private external fun jsUnlisten(unlisten: JsAny)

@JsFun("(err) => typeof err === 'string' ? err : (err?.message || String(err ?? 'Tauri 请求失败'))")
private external fun jsErrorMessage(err: JsAny?): String

@JsFun("(key, fallback) => { try { const v = window.localStorage.getItem(key); return v === null ? fallback : v === 'true'; } catch (e) { return fallback; } }")
private external fun jsGetBoolPref(key: String, fallback: Boolean): Boolean

@JsFun("(key, value) => { try { window.localStorage.setItem(key, value ? 'true' : 'false'); } catch (e) {} }")
private external fun jsSetBoolPref(key: String, value: Boolean)

@JsFun("""(kind) => {
    const Ctx = window.AudioContext || window.webkitAudioContext;
    if (!Ctx) return;
    const tones = kind === 'success'
        ? [[880, 0, 0.14]]
        : kind === 'cancelled'
            ? [[523.25, 0, 0.09], [392, 0.11, 0.11]]
            : kind === 'manifest_failed'
                ? [[659.25, 0, 0.08], [659.25, 0.12, 0.08], [440, 0.24, 0.14]]
                : [[220, 0, 0.14], [185, 0.16, 0.16]];
    const ctx = new Ctx();
    const gain = ctx.createGain();
    gain.gain.value = 0.08;
    gain.connect(ctx.destination);
    let ended = 0;
    ctx.resume().then(() => {
        const base = ctx.currentTime + 0.01;
        tones.forEach(([freq, offset, duration]) => {
            const osc = ctx.createOscillator();
            osc.frequency.value = freq;
            osc.connect(gain);
            osc.onended = () => {
                ended += 1;
                if (ended === tones.length) void ctx.close().catch(() => {});
            };
            osc.start(base + offset);
            osc.stop(base + offset + duration);
        });
    }).catch(() => ctx.close().catch(() => {}));
    const total = Math.max(...tones.map(([, offset, duration]) => offset + duration)) * 1000 + 800;
    setTimeout(() => { if (ctx.state !== 'closed') void ctx.close().catch(() => {}); }, total);
}""")
private external fun jsBeep(kind: String)

private suspend fun Promise<JsString>.awaitString(): String = suspendCancellableCoroutine { cont ->
    then(
        onFulfilled = { value ->
            if (cont.isActive) cont.resume(value.toString())
            null
        },
        onRejected = { err ->
            if (cont.isActive) cont.resumeWithException(IllegalStateException(jsErrorMessage(err)))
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

    override suspend fun listen(eventName: String, onPayload: (String) -> Unit): () -> Unit =
        suspendCancellableCoroutine { cont ->
            jsTauriListen(eventName, onPayload).then(
                onFulfilled = { unlisten ->
                    if (cont.isActive) {
                        cont.invokeOnCancellation { jsUnlisten(unlisten) }
                        cont.resume { jsUnlisten(unlisten) }
                    } else {
                        jsUnlisten(unlisten)
                    }
                    null
                },
                onRejected = { err ->
                    if (cont.isActive) cont.resumeWithException(IllegalStateException(jsErrorMessage(err)))
                    null
                },
            )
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

    override fun beep(sound: ImportSound) = jsBeep(
        when (sound) {
            ImportSound.Success -> "success"
            ImportSound.Cancelled -> "cancelled"
            ImportSound.Failed -> "failed"
            ImportSound.ManifestFailed -> "manifest_failed"
        },
    )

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
