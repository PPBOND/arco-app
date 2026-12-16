// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// apps/arco-mobile/LICENSES/Apache-2.0.txt and apps/arco-mobile/NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/theme_moly_kit_light.rs`: unchanged apart from this
// header.

use makepad_widgets::*;

live_design! {
    // The Moly Kit theme lives under its own link so it never overrides Makepad's default theme
    // for the rest of the application.
    link theme_moly_kit_light;

    use link::theme::*;
    use link::widgets::*;

    pub Label = <Label> { padding: 0 }
}
