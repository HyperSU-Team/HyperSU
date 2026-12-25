package com.sukisu.ultra.lint

import com.android.tools.lint.client.api.IssueRegistry
import com.android.tools.lint.client.api.Vendor
import com.android.tools.lint.detector.api.CURRENT_API

class HyperSuIssueRegistry : IssueRegistry() {
    override val issues = listOf(
        SegmentedColumnScopeConditionDetector.ISSUE,
        DirectHorizontalPagerDetector.ISSUE,
        WearBoundaryDetector.ISSUE,
    )

    override val api = CURRENT_API
    override val vendor = Vendor(
        vendorName = "HyperSU",
        identifier = "com.sukisu.ultra.lint",
        feedbackUrl = "https://github.com/HyperSU-Team/HyperSU/issues",
    )
}
