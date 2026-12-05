package cam

interface PlatformBridge {
    val isTauri: Boolean
    val isMacOs: Boolean

    suspend fun invoke(cmd: String, payloadJson: String = "{}"): String
    fun listen(eventName: String, onPayload: (String) -> Unit)
    suspend fun chooseDirectory(title: String): String?
    suspend fun chooseFile(title: String, filterName: String, extensions: List<String>): String?
    suspend fun saveTextFile(title: String, defaultName: String, content: String): String?
    suspend fun openDirectory(path: String)
    suspend fun copyToClipboard(text: String)
    fun beep()
    fun getPreference(key: String, default: Boolean): Boolean
    fun setPreference(key: String, value: Boolean)
    suspend fun applyWindowTheme(dark: Boolean)
    suspend fun closeWindow()
}
