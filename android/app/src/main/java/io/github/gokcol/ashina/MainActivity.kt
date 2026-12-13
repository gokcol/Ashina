package io.github.gokcol.ashina

import android.app.Activity
import android.app.AlertDialog
import android.content.ClipData
import android.content.Intent
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.PointF
import android.net.Uri
import android.os.Bundle
import android.os.Build
import android.print.PrintManager
import android.text.InputFilter
import android.text.InputType
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import org.json.JSONArray
import org.json.JSONObject
import java.util.ArrayDeque
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

private const val OPEN_PDF = 11
private const val MERGE_PDF = 12
private const val SAVE_PDF = 13

// Old activity jobs must finish before a recreated activity loads the workspace.
private val worker = ThreadPoolExecutor(1, 1, 30L, TimeUnit.SECONDS, LinkedBlockingQueue()).apply {
    allowCoreThreadTimeOut(true)
}

class MainActivity : Activity() {
    private val ui by lazy { ReaderChrome(this) }

    private lateinit var workspace: Workspace
    private val positions by lazy { ReadingPositions(applicationContext) }
    private val preferences by lazy { getSharedPreferences("interface", MODE_PRIVATE) }
    private var document: WorkingPdf? = null
    private var tabs = emptyList<PdfTab>()
    private var pendingViewport: Viewport? = null
    private val pendingExternal = linkedSetOf<Uri>()
    private val pendingPickerResults = ArrayDeque<() -> Unit>()
    private var page = 0
    private var tool = Tool.READ
    private var busy = false
    private var rasterInFlight = false
    private var rasterAgain = false
    private var rasterTicket = 0L
    private var pendingMergeAt = 0
    private var pendingMergeTab: String? = null
    private var pendingSaveTab: String? = null
    private var closeAfterSave = false
    private var hasUndo = false
    private var fieldCache = emptyList<JSONObject>()
    private var searchHits = emptyList<JSONObject>()
    private var searchLimited = false
    private var hitIndex = -1
    private var query = ""

    private lateinit var root: LinearLayout
    private lateinit var frame: FrameLayout
    private lateinit var canvas: PdfCanvas
    private lateinit var home: View
    private lateinit var toolbar: FrameLayout
    private lateinit var tabStrip: DocumentTabs
    private lateinit var headerActions: LinearLayout
    private val modes = mutableMapOf<Tool, Button>()
    private lateinit var findButton: Button
    private lateinit var pagesButton: Button
    private lateinit var contextRow: LinearLayout
    private lateinit var footer: LinearLayout
    private lateinit var title: TextView
    private lateinit var pageStatus: Button
    private lateinit var previous: ImageButton
    private lateinit var next: ImageButton
    private lateinit var progress: ProgressBar

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        workspace = Workspace(applicationContext)
        pendingMergeAt = savedInstanceState?.getInt("mergeAt") ?: 0
        pendingMergeTab = savedInstanceState?.getString("mergeTab")
        pendingSaveTab = savedInstanceState?.getString("saveTab")
        closeAfterSave = savedInstanceState?.getBoolean("closeAfterSave") ?: false
        if (savedInstanceState == null) intent?.pdfViewUri()?.let(pendingExternal::add)
        makeLayout()
        work("Opening Ashina", { workspace.restore() }, ::showWorkspace)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        openFromIntent(intent)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putInt("mergeAt", pendingMergeAt)
        outState.putString("mergeTab", pendingMergeTab)
        outState.putString("saveTab", pendingSaveTab)
        outState.putBoolean("closeAfterSave", closeAfterSave)
        super.onSaveInstanceState(outState)
    }

    override fun onPause() {
        super.onPause()
        storeViewport()
    }

    private fun storeViewport() {
        val id = document?.tab?.id ?: return
        positions.write(id, ReadingPosition(page, pendingViewport ?: canvas.viewport()))
    }

    private fun Intent.pdfViewUri(): Uri? = if (action == Intent.ACTION_VIEW) data else null

    private fun openFromIntent(intent: Intent?) {
        val uri = intent?.pdfViewUri() ?: return
        pendingExternal.add(uri)
        openPending()
    }

    private fun openPending() {
        if (busy || isFinishing || isDestroyed) return
        while (!busy && pendingPickerResults.isNotEmpty()) pendingPickerResults.removeFirst().invoke()
        if (!busy && pendingExternal.isNotEmpty()) {
            val files = pendingExternal.toList()
            pendingExternal.clear()
            openPdfs(files)
        }
    }

    private fun button(title: String, icon: Int, kind: Control = Control.INLINE, action: () -> Unit) =
        ui.button(title, icon, kind) { if (!busy) action() }

    private fun iconButton(title: String, icon: Int, action: () -> Unit) =
        ui.iconButton(title, icon) { if (!busy) action() }

    private fun makeLayout() {
        val dp = ui::dp
        root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(ui.background)
        }
        root.setOnApplyWindowInsetsListener { view, insets ->
            if (Build.VERSION.SDK_INT >= 30) {
                val safe = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
                view.setPadding(safe.left, safe.top, safe.right, safe.bottom)
            } else {
                @Suppress("DEPRECATION")
                view.setPadding(insets.systemWindowInsetLeft, insets.systemWindowInsetTop,
                    insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
            }
            insets
        }

        val header = ui.row().apply {
            setBackgroundColor(ui.surface)
            setPaddingRelative(dp(16), dp(4), dp(8), dp(4))
        }
        header.addView(ImageView(this).apply {
            setImageResource(R.drawable.ashina_icon)
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }, LinearLayout.LayoutParams(dp(31), dp(31)).apply { marginEnd = dp(10) })
        title = ui.label("Ashina", 19f, emphasized = true).apply {
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        }
        header.addView(title, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        headerActions = ui.row().apply {
            addView(iconButton("Open PDFs", R.drawable.ic_open) { pick(OPEN_PDF) })
            addView(iconButton("Share PDF", R.drawable.ic_share) { confirmDraft { share() } })
            addView(iconButton("Document menu", R.drawable.ic_more) { documentMenu() })
        }
        header.addView(headerActions)
        root.addView(header)
        root.addView(ui.divider())
        tabStrip = DocumentTabs(this, ui, ::switchTab, ::closeTab)
        root.addView(tabStrip, LinearLayout.LayoutParams(-1, ui.dp(48)))

        val tools = ui.row().apply {
            setPaddingRelative(dp(4), dp(4), dp(4), dp(4))
        }
        fun mode(key: Tool, text: String, glyph: Int, action: () -> Unit) {
            tools.addView(button(text, glyph, Control.TOOL, action).also { modes[key] = it })
        }
        mode(Tool.READ, "Read", R.drawable.ic_read) { select(Tool.READ) }
        findButton = button("Find", R.drawable.ic_find, Control.TOOL) { findDialog() }
        tools.addView(findButton)
        mode(Tool.HIGHLIGHT, "Annotate", R.drawable.ic_annotate) { annotationMenu() }
        mode(Tool.DRAW, "Draw", R.drawable.ic_draw) { select(Tool.DRAW) }
        mode(Tool.SIGN, "Sign", R.drawable.ic_sign) { select(Tool.SIGN) }
        mode(Tool.FORM, "Forms", R.drawable.ic_forms) { confirmDraft { loadForms() } }
        pagesButton = button("Pages", R.drawable.ic_pages, Control.TOOL) { confirmDraft { pagesMenu() } }
        tools.addView(pagesButton)
        toolbar = FrameLayout(this).apply {
            setBackgroundColor(ui.surface)
            addView(object : HorizontalScrollView(this@MainActivity) {
                override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
                    val width = MeasureSpec.getSize(widthMeasureSpec).coerceAtMost(dp(480))
                    super.onMeasure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), heightMeasureSpec)
                }
            }.apply {
                isFillViewport = true
                isHorizontalScrollBarEnabled = false
                addView(tools)
            }, FrameLayout.LayoutParams(-2, -2, Gravity.CENTER_HORIZONTAL))
        }
        root.addView(toolbar)

        contextRow = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(ui.surface)
        }
        root.addView(contextRow)
        progress = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
            isIndeterminate = true
            indeterminateTintList = ColorStateList.valueOf(ui.accent)
            visibility = View.INVISIBLE
        }
        root.addView(progress, LinearLayout.LayoutParams(-1, dp(2)))

        canvas = PdfCanvas(this).also {
            it.onTap = ::pageTap
            it.onHighlight = { start, end ->
                if (!busy) edit("highlight", "selection" to JSONArray().put(start.json()).put(end.json()))
            }
            it.onPageSwipe = { delta -> navigate(page + delta) }
            it.onDraftChanged = ::contextControls
            it.onRasterNeeded = ::renderViewport
        }
        frame = FrameLayout(this)
        frame.addView(canvas, FrameLayout.LayoutParams(-1, -1))
        home = makeHome()
        frame.addView(home, FrameLayout.LayoutParams(-1, -1))
        root.addView(frame, LinearLayout.LayoutParams(-1, 0, 1f))

        footer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(ui.surface)
            addView(ui.divider())
        }
        val pager = ui.row().apply { gravity = Gravity.CENTER }
        previous = iconButton("Previous page", R.drawable.ic_left) { navigate(page - 1) }
        pageStatus = button("Go to page", R.drawable.ic_pages) { jumpDialog() }
        next = iconButton("Next page", R.drawable.ic_right) { navigate(page + 1) }
        pager.addView(previous)
        pager.addView(pageStatus)
        pager.addView(next)
        footer.addView(FrameLayout(this).apply {
            addView(pager, FrameLayout.LayoutParams(-2, -2, Gravity.CENTER))
            addView(iconButton("Fit page", R.drawable.ic_fit) { canvas.fitPage() },
                FrameLayout.LayoutParams(dp(48), dp(48), Gravity.END or Gravity.CENTER_VERTICAL).apply {
                    marginEnd = dp(6)
                })
        }, LinearLayout.LayoutParams(-1, dp(54)))
        root.addView(footer)
        setContentView(root)
        configureSystemBars()
        refresh()
    }

    private fun configureSystemBars() {
        val dark = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        window.statusBarColor = Color.TRANSPARENT
        window.navigationBarColor = Color.TRANSPARENT
        if (Build.VERSION.SDK_INT >= 29) window.isNavigationBarContrastEnforced = false
        if (Build.VERSION.SDK_INT < 35) {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = View.SYSTEM_UI_FLAG_LAYOUT_STABLE or
                View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION or
                (if (!dark && Build.VERSION.SDK_INT < 30)
                    View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR else 0)
        }
        if (Build.VERSION.SDK_INT >= 30) {
            val lightBars = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            window.insetsController?.setSystemBarsAppearance(if (dark) 0 else lightBars, lightBars)
        }
    }

    private fun makeHome(): View {
        val dp = ui::dp
        val card = object : LinearLayout(this) {
            override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
                val width = MeasureSpec.getSize(widthMeasureSpec).coerceAtMost(dp(346))
                super.onMeasure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), heightMeasureSpec)
            }
        }.apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(dp(28), dp(24), dp(28), dp(20))
            background = ui.homeSurface()
            addView(ImageView(this@MainActivity).apply {
                setImageResource(R.drawable.ashina_home_art)
                importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            }, LinearLayout.LayoutParams(dp(156), dp(111)).apply { bottomMargin = dp(19) })
            addView(button("Open PDFs", R.drawable.ic_open, Control.PRIMARY) { pick(OPEN_PDF) },
                LinearLayout.LayoutParams(-1, dp(50)))
            addView(button("New blank PDF", R.drawable.ic_new_file, Control.OUTLINED) { blank() },
                LinearLayout.LayoutParams(-1, dp(48)).apply { topMargin = dp(10) })
            addView(button("Privacy policy", R.drawable.ic_lock) { showPrivacyPolicy() })
        }
        return ScrollView(this).apply {
            isFillViewport = true
            isVerticalScrollBarEnabled = false
            addView(FrameLayout(this@MainActivity).apply {
                setPadding(dp(20), dp(18), dp(20), dp(28))
                addView(card, FrameLayout.LayoutParams(-2, -2, Gravity.CENTER))
            }, FrameLayout.LayoutParams(-1, -2))
        }
    }

    private fun refresh() {
        val doc = document
        title.text = doc?.title ?: "Ashina"
        val readerVisibility = if (doc == null) View.GONE else View.VISIBLE
        canvas.visibility = readerVisibility
        toolbar.visibility = readerVisibility
        footer.visibility = readerVisibility
        headerActions.visibility = readerVisibility
        tabStrip.visibility = if (tabs.isEmpty()) View.GONE else View.VISIBLE
        tabStrip.update(tabs, doc?.tab?.id)
        home.visibility = if (doc == null) View.VISIBLE else View.GONE
        frame.setBackgroundColor(if (doc == null) ui.background else ui.reader)
        if (doc != null) {
            pageStatus.text = "${page + 1} / ${doc.info.sizes.size}"
            pageStatus.contentDescription = "Page ${page + 1} of ${doc.info.sizes.size}. Go to page"
            previous.isEnabled = page > 0
            next.isEnabled = page < doc.info.sizes.lastIndex
            canvas.contentDescription = "PDF page ${page + 1} of ${doc.info.sizes.size}"
            val active = if (tool == Tool.NOTE) Tool.HIGHLIGHT else tool
            modes.forEach { (key, view) -> view.isSelected = key == active && searchHits.isEmpty() }
            findButton.isSelected = searchHits.isNotEmpty()
            modes.getValue(Tool.HIGHLIGHT).isEnabled = doc.info.editable || doc.info.notes.isNotEmpty()
            modes.getValue(Tool.DRAW).isEnabled = doc.info.editable
            modes.getValue(Tool.SIGN).isEnabled = doc.info.editable
            pagesButton.isEnabled = doc.info.editable
        }
        contextControls()
    }

    private fun contextControls() {
        contextRow.removeAllViews()
        val doc = document
        val visible = doc != null && (tool != Tool.READ || searchHits.isNotEmpty() || !doc.info.editable)
        contextRow.visibility = if (visible) View.VISIBLE else View.GONE
        if (!visible) return

        val row = ui.row().apply { setPaddingRelative(ui.dp(9), 0, ui.dp(5), 0) }
        fun hint(text: String) {
            row.addView(ui.label(text, 13f, ui.muted).apply {
                maxLines = 1
                maxWidth = ui.dp(240)
                ellipsize = TextUtils.TruncateAt.END
                setPaddingRelative(ui.dp(5), 0, ui.dp(4), 0)
            }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }
        when {
            searchHits.isNotEmpty() -> {
                val suffix = if (searchLimited) "+" else ""
                hint("${hitIndex + 1} / ${searchHits.size}$suffix  ·  $query")
                row.addView(iconButton("Previous match", R.drawable.ic_up) { selectHit(hitIndex - 1) })
                row.addView(iconButton("Next match", R.drawable.ic_down) { selectHit(hitIndex + 1) })
                row.addView(iconButton("Close search", R.drawable.ic_close) { clearSearch(); refresh() })
            }
            tool == Tool.DRAW || tool == Tool.SIGN -> {
                if (tool == Tool.DRAW) {
                    val finger = canvas.fingerDraw
                    row.addView(button(if (finger) "Finger on" else "Pen only",
                        if (finger) R.drawable.ic_touch else R.drawable.ic_draw) {
                        canvas.fingerDraw = !canvas.fingerDraw
                        preferences.edit().putBoolean("fingerDraw", canvas.fingerDraw).apply()
                        contextControls()
                    }.apply { isSelected = finger })
                    row.addView(View(this), LinearLayout.LayoutParams(0, 1, 1f))
                } else hint("Write on the page")
                row.addView(iconButton("Undo stroke", R.drawable.ic_undo) {
                    canvas.undoStroke()
                }.apply { isEnabled = canvas.hasDraft })
                row.addView(iconButton("Cancel drawing", R.drawable.ic_close) { select(Tool.READ) })
                row.addView(button("Done", R.drawable.ic_check, Control.PRIMARY) {
                    val command = if (tool == Tool.SIGN) "signature" else "ink"
                    edit(command, "strokes" to canvas.draftJson()) { canvas.clearDraft() }
                }.apply { isEnabled = canvas.hasDraft })
            }
            tool == Tool.FORM -> {
                hint("Tap a field to fill it")
                row.addView(button("Fields", R.drawable.ic_forms) { fieldsDialog() })
            }
            tool == Tool.NOTE -> {
                hint("Tap the page to place a note")
                row.addView(button("Notes", R.drawable.ic_note) { notesDialog() })
            }
            tool == Tool.HIGHLIGHT -> hint("Drag across text to highlight it")
            else -> {
                row.addView(ImageView(this).apply {
                    setImageResource(R.drawable.ic_lock)
                    imageTintList = ColorStateList.valueOf(ui.muted)
                    importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
                }, LinearLayout.LayoutParams(ui.dp(18), ui.dp(18)))
                hint("Read-only PDF")
            }
        }
        contextRow.addView(ui.divider())
        contextRow.addView(HorizontalScrollView(this).apply {
            isFillViewport = true
            isHorizontalScrollBarEnabled = false
            minimumHeight = ui.dp(48)
            addView(row, FrameLayout.LayoutParams(-1, -1))
        }, LinearLayout.LayoutParams(-1, ui.dp(48)))
    }

    private fun showDocument(doc: WorkingPdf, reset: Boolean) {
        document = doc
        page = page.coerceIn(0, doc.info.sizes.lastIndex)
        if (reset) pendingViewport = null
        canvas.setPage(doc.info.sizes[page], reset)
        canvas.fingerDraw = preferences.getBoolean("fingerDraw", true)
        updateMarks()
        refresh()
        if (reset) storeViewport()
        requestRaster()
    }

    private fun requestRaster() {
        val doc = document ?: return
        val scale = canvas.rasterScale()
        if (canvas.width <= 0 || scale <= 0f || isDestroyed) return
        val ticket = ++rasterTicket
        if (rasterInFlight) {
            rasterAgain = true
            return
        }
        val currentPage = page
        rasterInFlight = true
        worker.execute {
            val result = runCatching { RustCore.bitmap(doc.file, currentPage, scale) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                rasterInFlight = false
                if (ticket == rasterTicket && doc.file == document?.file && currentPage == page) {
                    result.onSuccess(canvas::setImage).onFailure { showError("Could not display page", it) }
                }
                if (rasterAgain) {
                    rasterAgain = false
                    requestRaster()
                }
            }
        }
    }

    private fun <T> work(description: String, job: () -> T, accept: (T) -> Unit) {
        if (busy || isDestroyed) return
        busy = true
        progress.visibility = View.VISIBLE
        worker.execute {
            val result = runCatching(job)
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                busy = false
                progress.visibility = View.INVISIBLE
                result.onSuccess(accept).onFailure { showError(description, it) }
                openPending()
            }
        }
    }

    private fun openPdfs(uris: List<Uri>) {
        if (uris.isEmpty()) return
        confirmDraft {
            storeViewport()
            work("Could not open PDFs", { workspace.open(uris) }) { result ->
                showWorkspace(result.view)
                if (result.errors.isNotEmpty()) {
                    val remaining = result.errors.size - 5
                    val message = result.errors.take(5).joinToString("\n") +
                        if (remaining > 0) "\n+$remaining more" else ""
                    AlertDialog.Builder(this).setTitle("Some PDFs could not open")
                        .setMessage(message).setPositiveButton("OK", null).show()
                }
            }
        }
    }

    private fun blank() = confirmDraft {
        storeViewport()
        work("Could not create PDF", { workspace.blank() }, ::showWorkspace)
    }

    private fun switchTab(tab: PdfTab) {
        if (busy || document?.tab?.id == tab.id) return
        confirmDraft {
            storeViewport()
            work("Could not open tab", { workspace.select(tab.id) }, ::showWorkspace)
        }
    }

    private fun closeTab(tab: PdfTab) {
        if (busy) return
        val action: () -> Unit = {
            if (tab.dirty) {
                AlertDialog.Builder(this).setTitle("Save changes to ${tab.title}?")
                    .setNegativeButton("Cancel", null)
                    .setNeutralButton("Discard") { _, _ -> removeTab(tab) }
                    .setPositiveButton("Save a copy") { _, _ -> pick(SAVE_PDF, tab, close = true) }
                    .show()
            } else removeTab(tab)
        }
        if (document?.tab?.id == tab.id) confirmDraft(action) else action()
    }

    private fun removeTab(tab: PdfTab) =
        work("Could not close tab", { workspace.close(tab.id) }, ::showWorkspace)

    private fun showWorkspace(view: WorkspaceView) = showWorkspace(view, null)

    private fun showWorkspace(view: WorkspaceView, jumpTo: Int?) {
        tabs = view.tabs
        hasUndo = view.canUndo
        val previous = document
        val active = view.active
        if (previous?.tab?.id == active?.tab?.id) {
            if (active != null && previous?.file != active.file) {
                clearSearch()
                fieldCache = emptyList()
                val reset = jumpTo != null || previous?.info?.sizes?.getOrNull(page) != active.info.sizes.getOrNull(page)
                if (jumpTo != null) page = jumpTo
                showDocument(active, reset)
            } else {
                document = active
                refresh()
            }
            return
        }

        document = active
        clearSearch()
        query = ""
        fieldCache = emptyList()
        tool = Tool.READ
        canvas.tool = tool
        pendingViewport = null
        if (active == null) {
            rasterTicket++
            canvas.clearPage()
            refresh()
            return
        }
        val reading = positions.read(active.tab.id)
        page = reading.page.coerceIn(0, active.info.sizes.lastIndex)
        pendingViewport = reading.viewport
        canvas.setPage(active.info.sizes[page], true)
        canvas.fingerDraw = preferences.getBoolean("fingerDraw", true)
        refresh()
        canvas.post(::renderViewport)
    }

    private fun renderViewport() {
        if (canvas.width <= 0 || canvas.height <= 0) return
        pendingViewport?.let(canvas::restoreViewport)
        pendingViewport = null
        requestRaster()
    }

    private fun edit(command: String, vararg args: Pair<String, Any>, committed: () -> Unit = {}) {
        val id = document?.tab?.id ?: return
        val targetPage = page
        work("Could not update PDF", { workspace.edit(id, command, "page" to targetPage, *args) }) { view ->
            showWorkspace(view)
            committed()
            if (tool == Tool.FORM) loadForms()
        }
    }

    private fun select(nextTool: Tool) {
        if (nextTool == tool) return
        confirmDraft {
            clearSearch()
            tool = nextTool
            canvas.tool = tool
            refresh()
        }
    }

    private fun confirmDraft(action: () -> Unit) {
        if (!canvas.hasDraft) {
            action()
            return
        }
        AlertDialog.Builder(this).setTitle("Discard the unfinished drawing?")
            .setMessage("Tap Done to add it to the PDF before leaving this tool.")
            .setNegativeButton("Keep editing", null)
            .setPositiveButton("Discard") { _, _ -> canvas.clearDraft(); action() }.show()
    }

    private fun navigate(index: Int) {
        val doc = document ?: return
        if (busy || index == page || index !in doc.info.sizes.indices) return
        confirmDraft {
            page = index
            showDocument(doc, true)
        }
    }

    private fun jumpDialog() {
        val doc = document ?: return
        numberDialog("Go to page", "Page number (1–${doc.info.sizes.size})", page + 1, doc.info.sizes.size) {
            navigate(it - 1)
        }
    }

    private fun annotationMenu() {
        val doc = document ?: return
        ui.showMenu("Annotate", buildList {
            if (doc.info.editable) {
                add(MenuAction("Highlight text", R.drawable.ic_highlight) { select(Tool.HIGHLIGHT) })
                add(MenuAction("Add a note", R.drawable.ic_note) { select(Tool.NOTE) })
            }
            add(MenuAction("Read notes", R.drawable.ic_read) { notesDialog() })
        })
    }

    private fun pageTap(point: PointF) {
        if (busy) return
        val doc = document ?: return
        if (tool == Tool.FORM) {
            val field = fieldCache.firstOrNull { field ->
                field.getJSONArray("widgets").objects().any { it.getInt("page") == page &&
                    it.getJSONArray("rect").rect().contains(point.x, point.y) }
            }
            if (field != null) editField(field)
            return
        }
        val note = doc.info.notes.lastOrNull { it.page == page && it.rect.contains(point.x, point.y) }
        if (note != null && (tool == Tool.READ || tool == Tool.NOTE)) {
            showNote(note)
        } else if (tool == Tool.NOTE && doc.info.editable) {
            inputDialog("Add note", "Note", "", true, 4000) { value ->
                if (value.isNotBlank()) edit("note", "text" to value, "point" to point.json(), "author" to "Ashina Android")
                else toast("Enter a note first")
            }
        }
    }

    private fun showNote(note: PdfNote) {
        AlertDialog.Builder(this).setTitle(note.author.ifBlank { "Note" })
            .setMessage(note.text).setPositiveButton("Done", null).show()
    }

    private fun notesDialog() {
        val notes = document?.info?.notes.orEmpty()
        if (notes.isEmpty()) { toast("No Ashina notes in this PDF"); return }
        AlertDialog.Builder(this).setTitle("Notes")
            .setItems(notes.map { "Page ${it.page + 1}  ·  ${it.text.replace('\n', ' ').take(95)}" }.toTypedArray()) { _, index ->
                val note = notes[index]
                if (note.page == page) showNote(note)
                else confirmDraft { navigate(note.page); showNote(note) }
            }.setNegativeButton("Close", null).show()
    }

    private fun findDialog() {
        val doc = document ?: return
        confirmDraft {
            inputDialog("Find in PDF", "Search text", query, false, 200) { value ->
                val entered = value.trim()
                if (entered.isEmpty()) return@inputDialog
                work("Could not search PDF", { RustCore.request("search", "input" to doc.file.path, "query" to entered) }) { result ->
                    tool = Tool.READ
                    canvas.tool = tool
                    query = entered
                    searchHits = result.getJSONArray("hits").objects()
                    searchLimited = result.getBoolean("limited")
                    if (searchHits.isEmpty()) {
                        hitIndex = -1
                        updateMarks()
                        refresh()
                        toast("No searchable text matches “$entered”")
                    } else selectHit(searchHits.indexOfFirst { it.getInt("page") >= page }.coerceAtLeast(0))
                }
            }
        }
    }

    private fun selectHit(index: Int) {
        val doc = document ?: return
        if (searchHits.isEmpty()) return
        hitIndex = (index + searchHits.size) % searchHits.size
        val match = searchHits[hitIndex]
        val selectedPage = match.getInt("page")
        val changedPage = selectedPage != page
        page = selectedPage
        showDocument(doc, changedPage)
        val first = match.getJSONArray("rects").optJSONArray(0)?.rect() ?: return
        val size = doc.info.sizes[page]
        if (canvas.viewport().zoom > 1.1f) {
            canvas.restoreViewport(Viewport(canvas.viewport().zoom, first.centerX() / size.x, first.centerY() / size.y))
            requestRaster()
        }
    }

    private fun clearSearch() {
        searchHits = emptyList()
        hitIndex = -1
        updateMarks()
    }

    private fun updateMarks() {
        val hit = searchHits.getOrNull(hitIndex)
        canvas.marks = when {
            hit != null && hit.getInt("page") == page -> hit.getJSONArray("rects").let { rects ->
                List(rects.length()) { rects.getJSONArray(it).rect() }
            }
            tool == Tool.FORM -> fieldCache.flatMap { field ->
                field.getJSONArray("widgets").objects().filter { it.getInt("page") == page }
                    .map { it.getJSONArray("rect").rect() }
            }
            else -> emptyList()
        }
    }

    private fun loadForms() {
        val doc = document ?: return
        work("Could not read form fields", { RustCore.request("fields", "input" to doc.file.path) }) { result ->
            clearSearch()
            fieldCache = result.getJSONArray("fields").objects()
            tool = Tool.FORM
            canvas.tool = tool
            updateMarks()
            refresh()
            if (fieldCache.isEmpty()) toast("No supported form fields in this PDF")
        }
    }

    private fun fieldsDialog() {
        if (fieldCache.isEmpty()) { toast("No supported form fields in this PDF"); return }
        val rows = fieldCache.map { field ->
            val value = field.getString("value").takeUnless { it.isBlank() || it == "Off" }
            field.getString("name") + if (value == null) "" else "  ·  $value"
        }
        AlertDialog.Builder(this).setTitle("Form fields").setItems(rows.toTypedArray()) { _, index ->
            val field = fieldCache[index]
            val fieldPage = field.getJSONArray("widgets").optJSONObject(0)?.getInt("page")
            if (fieldPage != null) navigate(fieldPage)
            editField(field)
        }.setNegativeButton("Close", null).show()
    }

    private fun editField(field: JSONObject) {
        if (document?.info?.editable != true) { toast("This PDF is read-only"); return }
        if (!field.isNull("reason")) { toast(field.getString("reason")); return }
        val name = field.getString("name")
        val value = field.getString("value")
        val id = field.getJSONArray("id")
        val change: (String) -> Unit = { edit("fill", "id" to id, "value" to it) }
        if (field.getString("input") == "text") {
            inputDialog(name, "Field value", value, field.getBoolean("multiline"), 8000, change)
            return
        }
        val choices = field.getJSONArray("choices")
        val keys = mutableListOf(if (field.getBoolean("button")) "Off" else "")
        val captions = mutableListOf("Clear selection")
        for (index in 0 until choices.length()) {
            val pair = choices.getJSONArray(index)
            keys.add(pair.getString(0))
            captions.add(pair.getString(1))
        }
        AlertDialog.Builder(this).setTitle(name).setSingleChoiceItems(captions.toTypedArray(), keys.indexOf(value)) { dialog, index ->
            dialog.dismiss()
            change(keys[index])
        }.setNegativeButton("Cancel", null).show()
    }

    private fun pagesMenu() {
        val doc = document ?: return
        ui.showMenu("Pages", listOf(
            MenuAction("Go to page", R.drawable.ic_pages) { jumpDialog() },
            MenuAction("Move page ${page + 1}", R.drawable.ic_order) {
                numberDialog("Move page ${page + 1}", "New position (1–${doc.info.sizes.size})",
                    page + 1, doc.info.sizes.size) { position ->
                    val destination = position - 1
                    if (destination != page) {
                        val order = doc.info.sizes.indices.toMutableList()
                        order.add(destination, order.removeAt(page))
                        edit("reorder", "order" to JSONArray(order)) { navigate(destination) }
                    }
                }
            },
            MenuAction("Rotate page right", R.drawable.ic_rotate_right) { edit("rotate", "clockwise" to true) },
            MenuAction("Rotate page left", R.drawable.ic_rotate_left) { edit("rotate", "clockwise" to false) },
            MenuAction("Insert PDF after this page", R.drawable.ic_new_file) {
                pendingMergeAt = page + 1
                pick(MERGE_PDF, doc.tab)
            },
            MenuAction("Append PDF", R.drawable.ic_open) {
                pendingMergeAt = doc.info.sizes.size
                pick(MERGE_PDF, doc.tab)
            }
        ))
    }

    private fun documentMenu() {
        val doc = document ?: return
        ui.showMenu("Document", buildList {
            add(MenuAction("New blank PDF", R.drawable.ic_new_file) { blank() })
            add(MenuAction("Save a PDF copy", R.drawable.ic_save) { confirmDraft { pick(SAVE_PDF, doc.tab) } })
            add(MenuAction("Print PDF", R.drawable.ic_print) { confirmDraft { printPdf() } })
            add(MenuAction("Share PDF", R.drawable.ic_share) { confirmDraft { share() } })
            add(MenuAction("Form fields", R.drawable.ic_forms) { confirmDraft { loadForms() } })
            if (doc.info.editable) {
                add(MenuAction("Page tools", R.drawable.ic_pages) { confirmDraft { pagesMenu() } })
            }
            if (hasUndo) {
                add(MenuAction("Undo last PDF change", R.drawable.ic_undo) {
                    confirmDraft {
                        work("Could not undo", workspace::undo) {
                            showWorkspace(it)
                            if (tool == Tool.FORM) loadForms()
                        }
                    }
                })
            }
            add(MenuAction("Privacy policy", R.drawable.ic_lock) { showPrivacyPolicy() })
        })
    }

    private fun showPrivacyPolicy() {
        val policy = assets.open("privacy-policy.txt").bufferedReader().use { it.readText().trimEnd() }
        AlertDialog.Builder(this).setTitle("Privacy policy").setMessage(policy)
            .setPositiveButton("Done", null).show()
    }

    private fun share() {
        val tab = document?.tab ?: return
        work("Could not prepare PDF to share", { workspace.shareCopy(tab.id) }) { uri ->
            val intent = Intent(Intent.ACTION_SEND).apply {
                type = "application/pdf"
                putExtra(Intent.EXTRA_STREAM, uri)
                clipData = ClipData.newRawUri(tab.title, uri)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            try {
                startActivity(Intent.createChooser(intent, "Share PDF"))
            } catch (error: Exception) {
                showError("Could not open Android Share", error)
            }
        }
    }

    private fun printPdf() {
        val doc = document ?: return
        val manager = getSystemService(PrintManager::class.java)
        if (manager == null) {
            toast("Printing is unavailable on this device")
            return
        }
        work("Could not prepare PDF for printing", { workspace.printCopy(doc.tab.id) }) { file ->
            val adapter = PdfPrintAdapter(file, doc.title, doc.info.sizes.size, worker)
            try {
                checkNotNull(manager.print(doc.title, adapter, null)) { "Android could not start the print job" }
            } catch (error: Exception) {
                adapter.onFinish()
                showError("Could not open Android Print", error)
            }
        }
    }

    @Suppress("DEPRECATION")
    private fun pick(request: Int, tab: PdfTab? = null, close: Boolean = false) {
        val intent = Intent(if (request == SAVE_PDF) Intent.ACTION_CREATE_DOCUMENT else Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "application/pdf"
            if (request == OPEN_PDF) putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
            if (request == SAVE_PDF) putExtra(Intent.EXTRA_TITLE, tab?.title ?: "Ashina.pdf")
        }
        if (request == MERGE_PDF) pendingMergeTab = tab?.id
        if (request == SAVE_PDF) {
            pendingSaveTab = tab?.id
            closeAfterSave = close
        }
        try {
            startActivityForResult(intent, request)
        } catch (error: Exception) {
            showError("Could not open Android Files", error)
        }
    }

    @Deprecated("Uses the Android Storage Access Framework")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        super.onActivityResult(request, result, data)
        val files = if (result == RESULT_OK && data != null) {
            buildList {
                data.clipData?.let { clip ->
                    for (index in 0 until clip.itemCount) clip.getItemAt(index).uri?.let(::add)
                }
                data.data?.let(::add)
            }.distinct()
        } else emptyList()
        pendingPickerResults.addLast { handlePickerResult(request, files) }
        openPending()
    }

    private fun handlePickerResult(request: Int, files: List<Uri>) {
        when (request) {
            OPEN_PDF -> openPdfs(files)
            MERGE_PDF -> {
                val id = pendingMergeTab
                pendingMergeTab = null
                val uri = files.firstOrNull() ?: return
                if (id == null) return
                val at = pendingMergeAt
                work("Could not merge PDF", { workspace.insert(id, uri, at) }) { view ->
                    val editedActive = id == view.active?.tab?.id
                    showWorkspace(view, at.takeIf { editedActive })
                    if (editedActive && tool == Tool.FORM) loadForms()
                }
            }
            SAVE_PDF -> {
                val id = pendingSaveTab
                val close = closeAfterSave
                pendingSaveTab = null
                closeAfterSave = false
                val uri = files.firstOrNull() ?: return
                if (id == null) return
                work("Could not save PDF copy", { workspace.saveCopy(id, uri, close) }) {
                    showWorkspace(it)
                    toast("PDF copy saved")
                }
            }
        }
    }

    private fun numberDialog(heading: String, hint: String, value: Int, max: Int, action: (Int) -> Unit) {
        inputDialog(heading, hint, value.toString(), false, 6, { input ->
            val entered = input.toIntOrNull()
            if (entered != null && entered in 1..max) action(entered)
            else toast("Enter a number from 1 to $max")
        }, number = true)
    }

    private fun inputDialog(heading: String, hint: String, value: String, multiline: Boolean, limit: Int, action: (String) -> Unit) =
        inputDialog(heading, hint, value, multiline, limit, action, false)

    private fun inputDialog(heading: String, hint: String, value: String, multiline: Boolean, limit: Int, action: (String) -> Unit, number: Boolean) {
        val input = EditText(this).apply {
            this.hint = hint
            inputType = when {
                number -> InputType.TYPE_CLASS_NUMBER
                multiline -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                else -> InputType.TYPE_CLASS_TEXT
            }
            filters = arrayOf(InputFilter.LengthFilter(limit))
            setSingleLine(!multiline)
            setText(value)
            setTextColor(ui.ink)
            setHintTextColor(ui.muted)
            background = ui.shape(ui.background, 12, ui.outline)
            setPaddingRelative(ui.dp(13), ui.dp(12), ui.dp(13), ui.dp(12))
            if (number) selectAll() else setSelection(text.length)
            if (multiline) minLines = 3
        }
        val wrapper = FrameLayout(this).apply {
            setPadding(ui.dp(18), ui.dp(8), ui.dp(18), ui.dp(4))
            addView(input)
        }
        val dialog = AlertDialog.Builder(this).setTitle(heading).setView(wrapper)
            .setNegativeButton("Cancel", null).setPositiveButton("OK") { _, _ -> action(input.text.toString()) }.create()
        input.requestFocus()
        @Suppress("DEPRECATION")
        dialog.window?.setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE)
        dialog.show()
    }

    private fun showError(message: String, error: Throwable) {
        AlertDialog.Builder(this).setTitle(message)
            .setMessage(error.message.orEmpty().take(600)).setPositiveButton("OK", null).show()
    }

    private fun toast(message: String) = Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
}
