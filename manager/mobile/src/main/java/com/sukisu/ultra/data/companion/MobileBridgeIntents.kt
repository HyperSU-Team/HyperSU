package com.sukisu.ultra.data.companion

import android.content.Context
import android.content.Intent
import com.sukisu.ultra.ui.companion.BridgeRequestActivity
import com.sukisu.ultra.ui.companion.WearBridgeSetupActivity

internal class MobileBridgeIntents : BridgeIntents {
    override fun ongoing(context: Context): Intent = Intent(context, WearBridgeSetupActivity::class.java)

    override fun request(context: Context, requestId: String): Intent = Intent(context, BridgeRequestActivity::class.java)
        .putExtra(BridgeActivityLaunch.REQUEST, requestId)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
}
