package io.github.gokcol.ashina

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Rect
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView

internal class DocumentTabs(
    context: Context,
    private val ui: ReaderChrome,
    private val select: (PdfTab) -> Unit,
    private val close: (PdfTab) -> Unit
) : HorizontalScrollView(context) {
    private data class Label(val id: String, val title: String, val dirty: Boolean)

    private val row = ui.row()
    private var labels = emptyList<Label>()
    private var activeId: String? = null

    init {
        isHorizontalScrollBarEnabled = false
        setBackgroundColor(ui.background)
        row.setPaddingRelative(ui.dp(8), ui.dp(2), ui.dp(8), ui.dp(2))
        addView(row)
    }

    fun update(tabs: List<PdfTab>, selected: String?) {
        val next = tabs.map { Label(it.id, it.title, it.dirty) }
        if (next == labels && activeId == selected) return
        val reveal = selected != activeId || labels.size != next.size
        labels = next
        activeId = selected
        row.removeAllViews()
        var selectedView: View? = null
        for (tab in tabs) {
            val active = tab.id == selected
            val chip = ui.row().apply {
                background = ui.shape(
                    if (active) context.getColor(R.color.ashina_selected) else ui.surface,
                    10, if (active) context.getColor(R.color.ashina_art_detail) else ui.line
                )
                setPaddingRelative(ui.dp(1), 0, ui.dp(1), 0)
                layoutParams = LinearLayout.LayoutParams(-2, ui.dp(44)).apply { marginEnd = ui.dp(5) }
            }
            val caption = object : TextView(context) {
                override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
                    super.onInitializeAccessibilityNodeInfo(info)
                    info.className = "android.widget.Button"
                }
            }.apply {
                text = tab.title
                contentDescription = if (tab.dirty) "${tab.title}, unsaved changes" else tab.title
                textSize = 13f
                setTextColor(if (active) ui.accent else ui.ink)
                typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
                gravity = Gravity.CENTER_VERTICAL
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.MIDDLE
                minWidth = ui.dp(86)
                maxWidth = ui.dp(142)
                setPaddingRelative(ui.dp(10), 0, ui.dp(4), 0)
                isSelected = active
                isFocusable = true
                tooltipText = tab.title
                background = RippleDrawable(ColorStateList.valueOf(context.getColor(R.color.ashina_pressed)),
                    null, ui.shape(Color.WHITE, 9))
                setOnClickListener { select(tab) }
                if (tab.dirty) {
                    val dot = GradientDrawable().apply {
                        shape = GradientDrawable.OVAL
                        setColor(ui.accent)
                        setBounds(0, 0, ui.dp(5), ui.dp(5))
                    }
                    setCompoundDrawablesRelative(dot, null, null, null)
                    compoundDrawablePadding = ui.dp(5)
                }
            }
            chip.addView(caption, LinearLayout.LayoutParams(-2, -1))
            chip.addView(ui.iconButton("Close ${tab.title}", R.drawable.ic_close) { close(tab) }.apply {
                setPadding(ui.dp(12), ui.dp(14), ui.dp(12), ui.dp(14))
            }, LinearLayout.LayoutParams(ui.dp(37), -1))
            row.addView(chip)
            if (active) selectedView = chip
        }
        if (reveal) selectedView?.let { selectedChip ->
            post {
                if (selectedChip.parent == row) {
                    selectedChip.requestRectangleOnScreen(Rect(0, 0, selectedChip.width, selectedChip.height))
                }
            }
        }
    }
}
