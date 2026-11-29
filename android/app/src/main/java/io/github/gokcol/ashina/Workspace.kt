package io.github.gokcol.ashina

import android.content.ContentResolver
import android.content.Context
import android.database.MatrixCursor
import android.graphics.Bitmap
import android.graphics.PointF
import android.graphics.RectF
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.util.LruCache
import android.content.ContentProvider
import android.content.ContentValues
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.ArrayDeque
import java.util.UUID

object RustCore {
    init { System.loadLibrary("ashina_android_core") }
    private external fun call(request: String): String
    private external fun render(path: String, page: Int, scale: Float): ByteArray

    fun request(command: String, vararg args: Pair<String, Any>): JSONObject {
        val request = JSONObject().put("command", command)
        for ((key, value) in args) request.put(key, value)
        val response = JSONObject(call(request.toString()))
        if (response.has("error")) error(response.getString("error"))
        return response.getJSONObject("result")
    }

    fun bitmap(file: File, page: Int, scale: Float): Bitmap {
        val data = ByteBuffer.wrap(render(file.path, page, scale)).order(ByteOrder.LITTLE_ENDIAN)
        val width = data.int
        val height = data.int
        return Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888).apply {
            copyPixelsFromBuffer(data.slice())
        }
    }
}

internal fun JSONArray.objects(): List<JSONObject> = List(length(), ::getJSONObject)
internal fun JSONArray.rect() = RectF(
    getDouble(0).toFloat(), getDouble(1).toFloat(),
    getDouble(2).toFloat(), getDouble(3).toFloat()
)
internal fun PointF.json() = JSONArray().put(x.toDouble()).put(y.toDouble())

data class PdfNote(val page: Int, val rect: RectF, val text: String, val author: String)
data class PdfInfo(val sizes: List<PointF>, val editable: Boolean, val notes: List<PdfNote>) {
    companion object {
        fun parse(json: JSONObject): PdfInfo {
            val sizes = json.getJSONArray("sizes")
            val notes = json.getJSONArray("notes").objects().map {
                PdfNote(it.getInt("page"), it.getJSONArray("rect").rect(), it.getString("text"), it.getString("author"))
            }
            return PdfInfo(List(sizes.length()) { index ->
                val size = sizes.getJSONArray(index)
                PointF(size.getDouble(0).toFloat(), size.getDouble(1).toFloat())
            }, json.getBoolean("canEdit"), notes)
        }
    }
}

internal data class PdfTab(
    val id: String,
    val file: File,
    val title: String,
    val dirty: Boolean,
    val source: String? = null
)

internal data class WorkingPdf(val tab: PdfTab, val info: PdfInfo) {
    val file get() = tab.file
    val title get() = tab.title
}

internal data class WorkspaceView(val tabs: List<PdfTab>, val active: WorkingPdf?, val canUndo: Boolean)
internal data class OpenedPdfs(val view: WorkspaceView, val errors: List<String>)

internal data class ReadingPosition(val page: Int = 0, val viewport: Viewport = Viewport(1f, 0.5f, 0.5f))

internal class ReadingPositions(context: Context) {
    private val prefs = context.getSharedPreferences("interface", Context.MODE_PRIVATE)

    fun read(id: String): ReadingPosition {
        val value = prefs.getString("view:$id", null) ?: return ReadingPosition()
        return runCatching {
            val json = JSONObject(value)
            ReadingPosition(json.getInt("page"), Viewport(
                json.getDouble("zoom").toFloat(), json.getDouble("x").toFloat(), json.getDouble("y").toFloat()
            ))
        }.getOrDefault(ReadingPosition())
    }

    private fun update(id: String, position: ReadingPosition) = prefs.edit().putString("view:$id",
        JSONObject().put("page", position.page).put("zoom", position.viewport.zoom.toDouble())
            .put("x", position.viewport.x.toDouble()).put("y", position.viewport.y.toDouble()).toString()
    )

    fun write(id: String, position: ReadingPosition) = update(id, position).apply()

    fun migrate(id: String) {
        if (prefs.contains("view:$id")) return
        val legacy = ReadingPosition(prefs.getInt("page", 0), Viewport(
            prefs.getFloat("zoom", 1f), prefs.getFloat("pageX", 0.5f), prefs.getFloat("pageY", 0.5f)
        ))
        check(update(id, legacy).commit()) { "Could not migrate the saved reading position" }
    }

    fun remove(id: String) = prefs.edit().remove("view:$id").apply()
}

internal fun pdfName(label: String) =
    label.trim().replace(Regex("[/\\\\\u0000-\u001f]"), "_").take(116)
        .ifBlank { "Untitled" }.let { if (it.endsWith(".pdf", true)) it else "$it.pdf" }

internal fun ContentResolver.displayName(uri: Uri): String {
    val name = query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
        if (cursor.moveToFirst()) cursor.getString(0) else null
    }
    return pdfName(name ?: "Document")
}

// Operations run on the activity's serial background executor. Every PDF edit
// creates a new revision and commits the workspace before removing old files.
internal class Workspace(private val context: Context) {
    private val root = File(context.filesDir, "workspace").apply { mkdirs() }
    private val prefs = context.getSharedPreferences("document", Context.MODE_PRIVATE)
    private val positions = ReadingPositions(context)
    private val undo = ArrayDeque<PdfTab>()
    private val inspected = LruCache<File, PdfInfo>(6)
    private var tabs = emptyList<PdfTab>()
    private var current: WorkingPdf? = null
    private val revisionName = Regex("[0-9a-f-]{36}\\.pdf")

    fun restore(): WorkspaceView {
        val stored = prefs.getString("tabs", null)
        val restored = if (stored == null) {
            val revision = prefs.getString("revision", null)
            if (revision == null || !revisionName.matches(revision) || !File(root, revision).isFile) {
                emptyList()
            } else {
                val id = revision.removeSuffix(".pdf")
                positions.migrate(id)
                listOf(PdfTab(id, File(root, revision), prefs.getString("title", "Document.pdf")!!,
                    prefs.getBoolean("dirty", false)))
            }
        } else {
            JSONArray(stored).objects().map { record ->
                val revision = record.getString("revision")
                check(revisionName.matches(revision)) { "Invalid workspace revision" }
                PdfTab(record.getString("id"), File(root, revision), record.getString("title"),
                    record.getBoolean("dirty"), record.optString("source").ifEmpty { null })
            }
        }
        val id = prefs.getString("activeTab", null)
        val preferred = restored.firstOrNull { it.id == id }
        val active = sequenceOf(preferred).filterNotNull().plus(restored.asSequence().filter { it != preferred })
            .firstNotNullOfOrNull { runCatching { inspect(it) }.getOrNull() }
        commit(restored, active)
        prune()
        return view()
    }

    fun open(uris: List<Uri>): OpenedPdfs {
        val staged = tabs.toMutableList()
        val added = mutableListOf<PdfTab>()
        val errors = mutableListOf<String>()
        var selected: WorkingPdf? = null
        try {
            for (uri in uris.distinct()) {
                val source = uri.toString()
                val existing = staged.firstOrNull { it.source == source }
                var title = existing?.title ?: "PDF"
                val opened = runCatching {
                    if (existing != null) {
                        inspect(existing)
                    } else {
                        title = context.contentResolver.displayName(uri)
                        val file = newRevision()
                        withCandidate(file) {
                            import(uri, file)
                            val tab = PdfTab(newId(), file, title, false, source)
                            val pdf = inspect(tab)
                            staged.add(tab)
                            added.add(tab)
                            pdf
                        }
                    }
                }
                opened.onSuccess { if (selected == null) selected = it }
                    .onFailure { errors.add("$title — ${it.message.orEmpty().take(200).ifBlank { "Could not open PDF" }}") }
            }
            selected?.let { commit(staged, it) }
        } catch (error: Exception) {
            added.forEach { it.file.delete(); inspected.remove(it.file) }
            throw error
        }
        return OpenedPdfs(view(), errors)
    }

    fun blank(): WorkspaceView {
        val file = newRevision()
        return withCandidate(file) {
            val info = PdfInfo.parse(RustCore.request("blank", "output" to file.path))
            val tab = PdfTab(newId(), file, "Untitled.pdf", true)
            inspected.put(file, info)
            commit(tabs + tab, WorkingPdf(tab, info))
            view()
        }
    }

    fun select(id: String): WorkspaceView {
        if (current?.tab?.id != id) commit(tabs, inspect(tab(id)))
        return view()
    }

    fun close(id: String): WorkspaceView {
        val index = tabs.indexOfFirst { it.id == id }
        check(index >= 0) { "This tab is already closed" }
        val remaining = tabs.filter { it.id != id }
        val active = if (current?.tab?.id == id || current == null) {
            val neighbor = remaining.getOrNull(index.coerceAtMost(remaining.lastIndex))
            sequenceOf(neighbor).filterNotNull().plus(remaining.asSequence().filter { it != neighbor })
                .firstNotNullOfOrNull { runCatching { inspect(it) }.getOrNull() }
        } else current
        commit(remaining, active)
        undo.removeIf { it.id == id }
        positions.remove(id)
        prune()
        return view()
    }

    fun edit(id: String, command: String, vararg args: Pair<String, Any>): WorkspaceView {
        val previous = inspect(tab(id))
        check(previous.info.editable) { "This PDF is read-only" }
        val file = newRevision()
        withCandidate(file) {
            val info = PdfInfo.parse(RustCore.request(command, "input" to previous.file.path, "output" to file.path, *args))
            inspected.put(file, info)
            replace(WorkingPdf(previous.tab.copy(file = file, dirty = true), info))
        }
        undo.addLast(previous.tab)
        if (undo.count { it.id == id } > 5) undo.removeFirstOccurrence(undo.first { it.id == id })
        while (undo.sumOf { it.file.length() } > 128L * 1024 * 1024) undo.removeFirst()
        prune()
        return view()
    }

    fun insert(id: String, uri: Uri, at: Int): WorkspaceView {
        val addition = File.createTempFile("import-", ".pdf", context.cacheDir)
        try {
            import(uri, addition)
            return edit(id, "merge", "addition" to addition.path, "at" to at)
        } finally {
            addition.delete()
        }
    }

    fun undo(): WorkspaceView {
        val id = current?.tab?.id ?: return view()
        val previous = undo.lastOrNull { it.id == id } ?: return view()
        replace(inspect(previous))
        undo.removeLastOccurrence(previous)
        prune()
        return view()
    }

    fun saveCopy(id: String, uri: Uri, closeAfterSave: Boolean): WorkspaceView {
        val previous = inspect(tab(id))
        val resolver = context.contentResolver
        checkNotNull(resolver.openOutputStream(uri, "wt")) { "Could not open the destination" }.use { output ->
            previous.file.inputStream().use { it.copyTo(output) }
        }
        replace(previous.copy(tab = previous.tab.copy(dirty = false)))
        return if (closeAfterSave) close(id) else view()
    }

    fun shareCopy(id: String): Uri {
        val pdf = tab(id)
        val copy = snapshot(pdf, "shared")
        return Uri.Builder().scheme("content").authority("${context.packageName}.share")
            .appendPath(copy.name).appendPath(pdf.title).build()
    }

    fun printCopy(id: String): File = snapshot(tab(id), "printing")

    private fun snapshot(pdf: PdfTab, category: String): File {
        val directory = File(context.cacheDir, category).apply { mkdirs() }
        val expiry = System.currentTimeMillis() - 86_400_000L
        directory.listFiles()?.filter { it.lastModified() < expiry }?.forEach { it.delete() }
        val copy = File(directory, "${newId()}.pdf")
        return withCandidate(copy) { pdf.file.copyTo(copy) }
    }

    private fun view() = WorkspaceView(tabs, current, undo.any { it.id == current?.tab?.id })

    private fun tab(id: String) = checkNotNull(tabs.firstOrNull { it.id == id }) { "This tab is already closed" }

    private fun inspect(tab: PdfTab): WorkingPdf {
        val info = inspected.get(tab.file) ?: PdfInfo.parse(RustCore.request("inspect", "input" to tab.file.path))
            .also { inspected.put(tab.file, it) }
        return WorkingPdf(tab, info)
    }

    private fun replace(pdf: WorkingPdf) {
        commit(tabs.map { if (it.id == pdf.tab.id) pdf.tab else it },
            if (current?.tab?.id == pdf.tab.id) pdf else current)
    }

    private fun newId() = UUID.randomUUID().toString()
    private fun newRevision() = File(root, "${newId()}.pdf")

    private fun import(uri: Uri, file: File) {
        check(uri.scheme == ContentResolver.SCHEME_CONTENT) { "Choose a PDF from Android Files" }
        checkNotNull(context.contentResolver.openInputStream(uri)) { "Could not open the selected PDF" }.use { input ->
            copyBounded(input, file)
        }
    }

    private fun copyBounded(input: InputStream, file: File) {
        FileOutputStream(file).use { stream ->
            val buffer = ByteArray(32 * 1024)
            var total = 0L
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                total += count
                check(total <= 128L * 1024 * 1024) { "Choose a PDF smaller than 128 MiB" }
                stream.write(buffer, 0, count)
            }
            stream.fd.sync()
        }
    }

    private inline fun <T> withCandidate(file: File, job: () -> T): T = try {
        job()
    } catch (error: Exception) {
        file.delete()
        inspected.remove(file)
        throw error
    }

    private fun commit(next: List<PdfTab>, active: WorkingPdf?) {
        val records = JSONArray()
        for (tab in next) records.put(JSONObject().put("id", tab.id).put("title", tab.title)
            .put("revision", tab.file.name).put("dirty", tab.dirty).put("source", tab.source))
        check(prefs.edit().putString("tabs", records.toString()).putString("activeTab", active?.tab?.id)
            .remove("revision").remove("title").remove("dirty").commit()) { "Could not save the working tabs" }
        tabs = next.toList()
        current = active
    }

    private fun prune() {
        val retained = (tabs + undo).mapTo(mutableSetOf()) { it.file }
        root.listFiles()?.filter { revisionName.matches(it.name) && it !in retained }
            ?.forEach { it.delete(); inspected.remove(it) }
    }
}

class ShareProvider : ContentProvider() {
    override fun onCreate() = true
    override fun getType(uri: Uri) = "application/pdf"

    private fun file(uri: Uri): File {
        val segments = uri.pathSegments
        require(segments.size == 2 && segments[0].matches(Regex("[0-9a-f-]{36}\\.pdf")))
        return File(checkNotNull(context).cacheDir, "shared/${segments[0]}")
    }

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        require(mode == "r")
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?,
                       selectionArgs: Array<out String>?, sortOrder: String?): MatrixCursor {
        val pdf = file(uri)
        val columns = projection?.map { it }?.toTypedArray() ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        return MatrixCursor(columns, 1).apply {
            addRow(columns.map { name ->
                when (name) {
                    OpenableColumns.DISPLAY_NAME -> pdfName(uri.lastPathSegment.orEmpty())
                    OpenableColumns.SIZE -> pdf.length()
                    else -> null
                }
            })
        }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, selection: String?, args: Array<out String>?) = 0
    override fun update(uri: Uri, values: ContentValues?, selection: String?, args: Array<out String>?) = 0
}
