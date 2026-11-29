package io.github.gokcol.ashina

import android.app.AlertDialog
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.graphics.drawable.StateListDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.math.roundToInt

internal enum class Control { TOOL, INLINE, OUTLINED, PRIMARY }

internal data class MenuAction(val title: String, val icon: Int, val invoke: () -> Unit)

internal class ReaderChrome(private val context: Context) {
    val background = context.getColor(R.color.ashina_background)
    val surface = context.getColor(R.color.ashina_surface)
    val reader = context.getColor(R.color.ashina_reader)
    val line = context.getColor(R.color.ashina_line)
    val outline = context.getColor(R.color.ashina_outline)
    val ink = context.getColor(R.color.ashina_ink)
    val muted = context.getColor(R.color.ashina_muted)
    val accent = context.getColor(R.color.ashina_accent)
    private val accentInk = context.getColor(R.color.ashina_accent_ink)
    private val selected = context.getColor(R.color.ashina_selected)
    private val disabled = context.getColor(R.color.ashina_disabled)
    private val pressed = context.getColor(R.color.ashina_pressed)
    private val medium = Typeface.create("sans-serif-medium", Typeface.NORMAL)

    fun dp(value: Int) = (context.resources.displayMetrics.density * value).roundToInt()

    fun row() = LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setBaselineAligned(false)
    }

    fun label(value: String, sp: Float, color: Int = ink, emphasized: Boolean = false) =
        TextView(context).apply {
            text = value
            textSize = sp
            setTextColor(color)
            if (emphasized) typeface = medium
        }

    fun shape(color: Int, radius: Int, border: Int? = null) = GradientDrawable().apply {
        setColor(color)
        cornerRadius = dp(radius).toFloat()
        if (border != null) setStroke(dp(1), border)
    }

    fun homeSurface() = GradientDrawable(
        GradientDrawable.Orientation.TOP_BOTTOM,
        intArrayOf(context.getColor(R.color.ashina_home_top), context.getColor(R.color.ashina_home_bottom))
    ).apply {
        cornerRadius = dp(26).toFloat()
        setStroke(dp(1), line)
    }

    fun divider() = View(context).apply {
        setBackgroundColor(line)
        layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(1))
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    fun button(
        title: String, icon: Int, kind: Control = Control.INLINE, action: () -> Unit
    ) = Button(context).apply {
        val tool = kind == Control.TOOL
        val primary = kind == Control.PRIMARY
        val active = intArrayOf(android.R.attr.state_selected)
        val disabledState = intArrayOf(-android.R.attr.state_enabled)

        text = title
        isAllCaps = false
        includeFontPadding = false
        setSingleLine(true)
        textSize = if (tool) 11f else 14f
        letterSpacing = 0f
        typeface = medium
        gravity = Gravity.CENTER
        minimumWidth = 0
        minWidth = 0
        minimumHeight = 0
        minHeight = 0
        stateListAnimator = null
        setTextColor(ColorStateList(
            arrayOf(disabledState, active, intArrayOf()),
            intArrayOf(disabled, accent, if (primary) accentInk else ink)
        ))
        val iconTint = ColorStateList(
            arrayOf(disabledState, active, intArrayOf()),
            intArrayOf(disabled, accent, if (primary) accentInk else muted)
        )
        val glyph = context.getDrawable(icon)!!.mutate().apply {
            val size = dp(if (tool) 22 else 19)
            setBounds(0, 0, size, size)
            setTintList(iconTint)
        }
        if (tool) setCompoundDrawables(null, glyph, null, null)
        else setCompoundDrawablesRelative(glyph, null, null, null)
        compoundDrawablePadding = dp(if (tool) 2 else 7)

        val radius = if (tool) 14 else 12
        val fill = StateListDrawable().apply {
            addState(disabledState, when (kind) {
                Control.PRIMARY -> shape(line, radius)
                Control.OUTLINED -> shape(Color.TRANSPARENT, radius, line)
                else -> shape(Color.TRANSPARENT, radius)
            })
            if (!primary) addState(active, shape(selected, radius))
            addState(intArrayOf(), when (kind) {
                Control.PRIMARY -> shape(accent, radius)
                Control.OUTLINED -> shape(surface, radius, outline)
                else -> shape(Color.TRANSPARENT, radius)
            })
        }
        background = RippleDrawable(ColorStateList.valueOf(pressed), fill, shape(Color.WHITE, radius))
        val padding = when {
            tool -> 1
            primary -> 15
            else -> 10
        }
        setPaddingRelative(dp(padding), if (tool) dp(7) else 0, dp(padding), if (tool) dp(5) else 0)
        layoutParams = LinearLayout.LayoutParams(
            if (tool) dp(49) else ViewGroup.LayoutParams.WRAP_CONTENT,
            dp(if (tool) 56 else 48),
            if (tool) 1f else 0f
        )
        setOnClickListener { action() }
    }

    fun iconButton(title: String, icon: Int, action: () -> Unit) = ImageButton(context).apply {
        contentDescription = title
        tooltipText = title
        stateListAnimator = null
        scaleType = ImageView.ScaleType.CENTER_INSIDE
        setImageResource(icon)
        imageTintList = ColorStateList(
            arrayOf(intArrayOf(-android.R.attr.state_enabled), intArrayOf()),
            intArrayOf(disabled, muted)
        )
        background = RippleDrawable(ColorStateList.valueOf(pressed), null, shape(Color.WHITE, 13))
        setPadding(dp(12), dp(12), dp(12), dp(12))
        layoutParams = LinearLayout.LayoutParams(dp(48), dp(48))
        setOnClickListener { action() }
    }

    fun showMenu(title: String, actions: List<MenuAction>) {
        val adapter = object : ArrayAdapter<MenuAction>(context, android.R.layout.simple_list_item_1, actions) {
            override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
                val entry = getItem(position)!!
                return ((convertView as? TextView) ?: label("", 16f).apply {
                    gravity = Gravity.CENTER_VERTICAL
                    setPaddingRelative(dp(23), dp(10), dp(20), dp(10))
                    minHeight = dp(50)
                    compoundDrawablePadding = dp(14)
                }).apply {
                    text = entry.title
                    val glyph = context.getDrawable(entry.icon)!!.mutate().apply {
                        setBounds(0, 0, dp(21), dp(21))
                        setTint(accent)
                    }
                    setCompoundDrawablesRelative(glyph, null, null, null)
                }
            }
        }
        AlertDialog.Builder(context).setTitle(title).setAdapter(adapter) { _, position ->
            actions[position].invoke()
        }.show()
    }
}
