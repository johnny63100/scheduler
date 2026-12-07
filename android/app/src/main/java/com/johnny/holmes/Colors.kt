package com.johnny.holmes

import android.content.Context
import android.os.Build
import android.widget.RemoteViews

/**
 * Sets a widget text colour from a colour resource. On Android 12+ the home screen resolves it
 * itself, so the widget follows light/dark mode the moment it changes; before that the colour is
 * read now, in the current mode.
 */
fun RemoteViews.textColorRes(ctx: Context, viewId: Int, colorRes: Int) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        setColor(viewId, "setTextColor", colorRes)
    } else {
        setTextColor(viewId, ctx.getColor(colorRes))
    }
}
