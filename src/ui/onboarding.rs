use super::*;

pub(crate) fn loading(k: &'static Kit) -> El {
    let logo_ratio = brand::PIXEL_W as f32 / brand::PIXEL_H as f32;
    col()
        .key("loading")
        .w_full()
        .h_full()
        .center()
        .fill(k.c.page)
        .child(
            el().key("loading-logo")
                .role("image")
                .label("Loading HEY")
                .w(288.0)
                .aspect_ratio(logo_ratio)
                .pixels_fit(brand::dithered_logo(), SurfaceFit::Fit)
                .image_filter(ImageFilter::Nearest)
                .pixels_tint(k.c.text_muted),
        )
}

pub(crate) fn onboarding(state: &State, k: &'static Kit, titlebar_inset: f32) -> El {
    let c = &k.c;
    let top_pad = if titlebar_inset > 0.0 { 44.0 } else { 24.0 };
    let headline_font = TextStyle::new(20.0, 600.0).lh(25.0).tracking(-0.4);

    let primary_button = |label: &'static str, handler: fn(&mut State)| {
        k.interactive(
            el().key("sign-in")
                .role("button")
                .label(label)
                .h(38.0)
                .px(18.0)
                .center()
                .radius(k.radius.md)
                .fill(c.bg_inverse)
                .child(text(label).font(k.ty.ui_medium).color(c.text_inverse))
                .on_press(handler),
        )
    };

    let status_pill = |label: &'static str| {
        el().key("onboarding-status")
            .h(34.0)
            .px(14.0)
            .center()
            .radius(k.radius.md)
            .fill(c.layer_02)
            .border(1.0, c.border_weak)
            .child(text(label).font(k.ty.ui).color(c.text_muted))
    };

    let (body, hint) = if state.opening_mail {
        (
            col()
                .key("onboarding-content")
                .w_full()
                .gap(16.0)
                .child(
                    text("Opening your Imbox")
                        .font(headline_font)
                        .color(c.text_strong),
                )
                .child(row().child(status_pill("Loading mail…"))),
            "",
        )
    } else if state.login_in_flight {
        let mut action_row = row().gap(8.0).center_y();
        if let Some(url) = state.auth_url.clone() {
            action_row = action_row.child(
                k.interactive(
                    el().key("open-sign-in")
                        .role("button")
                        .label("Open sign-in page")
                        .h(32.0)
                        .px(12.0)
                        .center()
                        .radius(k.radius.sm)
                        .fill(c.layer_02)
                        .border(1.0, c.border_weak)
                        .child(text("Open link").font(k.ty.small_medium).color(c.text_base))
                        .on_press_tx(move |_: &mut State, tx| {
                            let _ = tx.open_url(&url);
                        }),
                ),
            );
        }
        action_row = action_row.child(
            k.interactive(
                el().key("cancel-sign-in")
                    .role("button")
                    .label("Cancel sign-in")
                    .h(32.0)
                    .px(10.0)
                    .center()
                    .radius(k.radius.sm)
                    .child(text("Cancel").font(k.ty.small).color(c.text_muted))
                    .on_press(cancel_login),
            ),
        );

        (
            col()
                .key("onboarding-content")
                .w_full()
                .gap(16.0)
                .child(
                    col()
                        .w_full()
                        .gap(6.0)
                        .child(
                            text("Finish in your browser")
                                .font(headline_font)
                                .color(c.text_strong),
                        )
                        .child(
                            text("Approve access to continue.")
                                .font(k.ty.ui)
                                .color(c.text_muted),
                        ),
                )
                .child(
                    col()
                        .w_full()
                        .gap(10.0)
                        .child(row().child(status_pill("Waiting for browser…")))
                        .child(action_row),
                ),
            "Esc Cancel",
        )
    } else if let Some(error) = &state.error {
        let heading = if state.startup_auth_failed {
            "Couldn’t reach HEY"
        } else {
            "Couldn’t sign in"
        };
        let retry_handler = if state.startup_auth_failed {
            retry_auth_status
        } else {
            start_login
        };
        let secondary = if state.startup_auth_failed {
            k.interactive(
                el().key("onboarding-secondary")
                    .role("button")
                    .label("Sign in")
                    .h(36.0)
                    .px(12.0)
                    .center()
                    .radius(k.radius.md)
                    .child(text("Sign in").font(k.ty.ui).color(c.text_muted))
                    .on_press(start_login),
            )
        } else {
            k.interactive(
                el().key("onboarding-secondary")
                    .role("button")
                    .label("Back")
                    .h(36.0)
                    .px(12.0)
                    .center()
                    .radius(k.radius.md)
                    .child(text("Back").font(k.ty.ui).color(c.text_muted))
                    .on_press(dismiss_onboarding_error),
            )
        };

        (
            col()
                .key("onboarding-content")
                .w_full()
                .gap(16.0)
                .child(
                    col()
                        .w_full()
                        .gap(6.0)
                        .child(text(heading).font(headline_font).color(c.text_strong))
                        .child(text(error).font(k.ty.small).color(c.danger.fg).w_full()),
                )
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(primary_button("Try again", retry_handler))
                        .child(secondary),
                ),
            "↩ Retry",
        )
    } else {
        (
            col()
                .key("onboarding-content")
                .w_full()
                .gap(18.0)
                .child(
                    col()
                        .w_full()
                        .gap(6.0)
                        .child(
                            text("Sign in to HEY")
                                .font(headline_font)
                                .color(c.text_strong),
                        )
                        .child(
                            text("Uses the official HEY CLI.")
                                .font(k.ty.ui)
                                .color(c.text_muted),
                        ),
                )
                .child(row().child(primary_button("Continue with HEY", start_login))),
            "↩ Continue",
        )
    };

    let mut footer = row()
        .key("onboarding-footer")
        .w_full()
        .center_y()
        .child(
            text("Unofficial client for HEY")
                .font(k.ty.small)
                .color(c.text_faint),
        )
        .child(el().grow(1.0));
    if !hint.is_empty() {
        footer = footer.child(text(hint).font(k.ty.small).color(c.text_faint));
    }

    let left = col()
        .key("onboarding-left")
        .w(390.0)
        .shrink()
        .h_full()
        .pt(top_pad)
        .pb(20.0)
        .px(32.0)
        .fill(c.bg_base)
        .border_sides([0.0, 1.0, 0.0, 0.0], c.border_weak)
        .child(el().grow(1.0))
        .child(body)
        .child(el().grow(1.0))
        .child(footer);

    let logo_ratio = brand::PIXEL_W as f32 / brand::PIXEL_H as f32;
    let right = col()
        .key("onboarding-art")
        .role("none")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .center()
        .padding(40.0)
        .fill(c.page)
        .child(
            el().key("hey-logo")
                .role("image")
                .label("HEY")
                .w_full()
                .max_w(brand::PIXEL_W as f32)
                .aspect_ratio(logo_ratio)
                .pixels_fit(brand::dithered_logo(), SurfaceFit::Fit)
                .image_filter(ImageFilter::Nearest)
                .pixels_tint(c.text_strong),
        );

    row()
        .key("onboarding")
        .w_full()
        .h_full()
        .fill(c.page)
        .child(left)
        .child(right)
}
