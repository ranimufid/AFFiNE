//! Integration tests for 28-flavour zero-writeback reading, external embed pointer shield,
//! HTML sandbox isolation, synced-doc cycle guard, surface-ref Group thumbnails, code block
//! toolbar (language/wrap/preview), TOC/DocInfo panel, and table row/column undo boundaries.

#[cfg(test)]
mod cases {
    use blocksuite_playground_doc::{
        read::{BlockContent, ExternalEmbedKind},
        schema::{BlockSpec, DatabaseSpec, ListType, ParagraphType, SurfaceElementSpec},
    };
    use ui::{
        AppContext as _, Application, Bounds, EntityInputHandler, HeadlessPlatform, WindowBounds,
        WindowOptions, audit_frame_snapshot, point, px, size,
    };
    use y_octo::{Any, SessionValue, TypePath, TypeTarget};

    use crate::{
        DocPanelTab, HOME_PAGE_ID, PlaygroundMode, PlaygroundOptions, PlaygroundTheme,
        PlaygroundView, compute_doc_stats, extract_toc_headings, overlays::OverlayEvent,
        register_bundled_fonts, room_client::DocState,
    };

    struct TestSession {
        platform: std::rc::Rc<HeadlessPlatform>,
        app: ui::ApplicationHandle,
        window: ui::WindowHandle<PlaygroundView>,
        hw: ui::HeadlessWindow,
    }

    impl TestSession {
        fn open(width: u32, height: u32, theme: PlaygroundTheme) -> Self {
            let platform = HeadlessPlatform::new(width, height, 1.0);
            let app = Application::with_platform(platform.clone()).run_embedded(|cx| {
                register_bundled_fonts(cx).unwrap();
            });
            let window = app.update(|cx| {
                cx.open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            point(px(0.0), px(0.0)),
                            size(px(width as f32), px(height as f32)),
                        ))),
                        ..Default::default()
                    },
                    |_, cx| {
                        cx.new(|cx| {
                            PlaygroundView::with_options(
                                PlaygroundOptions {
                                    theme,
                                    ..Default::default()
                                },
                                cx,
                            )
                        })
                    },
                )
                .unwrap()
            });
            let hw = platform.windows().into_iter().next().unwrap();
            Self {
                platform,
                app,
                window,
                hw,
            }
        }

        fn set_doc(&self, state: DocState) {
            self.app.update(|cx| {
                self.window
                    .update(cx, |v, _, cx| v.set_document(state, cx))
                    .unwrap();
            });
        }

        fn frame(&self) -> ui::FrameSnapshot {
            self.hw.request_frame();
            self.platform.run_until_parked();
            self.app.update(|cx| {
                self.window
                    .update(cx, |_, win, _| win.frame_snapshot().clone())
                    .unwrap()
            })
        }
    }

    #[test]
    fn all_28_blocksuite_flavours_render_with_zero_writeback_and_preserve_unknown_props() {
        let mut state = DocState::new("all-28-flavours", 701).unwrap();
        state
            .workspace
            .create_page(HOME_PAGE_ID, "All 28 Flavours", 1_795_700_000_000)
            .unwrap();
        {
            let page = state.workspace.ensure_page(HOME_PAGE_ID).unwrap();
            page.add_block(
                "b-page",
                BlockSpec::Page {
                    title: "All 28 Flavours".into(),
                },
                None,
                None,
                1,
            )
            .unwrap();
            page.add_block("b-surface", BlockSpec::Surface, Some("b-page"), None, 2)
                .unwrap();
            page.add_block(
                "b-note",
                BlockSpec::Note { xywh: None },
                Some("b-page"),
                None,
                3,
            )
            .unwrap();
            page.add_block(
                "b-frame",
                BlockSpec::Frame {
                    title: "Frame 1".into(),
                    xywh: Some("[0,0,240,160]".into()),
                    presentation_index: Some("a0".into()),
                },
                Some("b-surface"),
                None,
                4,
            )
            .unwrap();
            page.add_block(
                "b-edgeless-text",
                BlockSpec::EdgelessText {
                    xywh: Some("[20,20,160,40]".into()),
                },
                Some("b-surface"),
                None,
                5,
            )
            .unwrap();

            let note_specs: Vec<(&str, BlockSpec)> = vec![
                (
                    "b-para",
                    BlockSpec::Paragraph {
                        paragraph_type: ParagraphType::H1,
                        text: "Heading 1".into(),
                    },
                ),
                (
                    "b-list",
                    BlockSpec::List {
                        list_type: ListType::Todo,
                        text: "Task item".into(),
                        checked: false,
                        order: None,
                    },
                ),
                (
                    "b-code",
                    BlockSpec::Code {
                        language: Some("rust".into()),
                        text: "fn main() {}".into(),
                        caption: String::new(),
                    },
                ),
                ("b-divider", BlockSpec::Divider),
                (
                    "b-image",
                    BlockSpec::Image {
                        source_id: "img-1".into(),
                        caption: "Photo".into(),
                        width: 200.0,
                        height: 120.0,
                        xywh: None,
                    },
                ),
                (
                    "b-bookmark",
                    BlockSpec::Bookmark {
                        url: "https://affine.pro".into(),
                        title: Some("AFFiNE".into()),
                        description: Some("Workspace".into()),
                    },
                ),
                (
                    "b-attachment",
                    BlockSpec::Attachment {
                        name: "report.pdf".into(),
                        size: 1024,
                        mime_type: "application/pdf".into(),
                        source_id: "pdf-1".into(),
                        caption: String::new(),
                        embed: true,
                    },
                ),
                (
                    "b-latex",
                    BlockSpec::Latex {
                        latex: r"\frac{\sqrt{\pi}}{2}".into(),
                    },
                ),
                (
                    "b-callout",
                    BlockSpec::Callout {
                        icon: "\u{1F4A1}".into(),
                        background_color: Some("blue".into()),
                    },
                ),
                (
                    "b-table",
                    BlockSpec::Table {
                        rows: vec![vec!["A".into(), "B".into()]],
                    },
                ),
                ("b-database", BlockSpec::Database(DatabaseSpec::default())),
                (
                    "b-surface-ref",
                    BlockSpec::SurfaceRef {
                        reference: "b-frame".into(),
                        ref_flavour: "affine:frame".into(),
                        caption: String::new(),
                    },
                ),
                (
                    "b-embed-linked",
                    BlockSpec::EmbedLinkedDoc {
                        page_id: "doc:other".into(),
                        style: "horizontal".into(),
                        caption: String::new(),
                    },
                ),
                (
                    "b-embed-synced",
                    BlockSpec::EmbedSyncedDoc {
                        page_id: HOME_PAGE_ID.into(),
                        caption: String::new(),
                    },
                ),
                (
                    "b-embed-yt",
                    BlockSpec::ExternalEmbed {
                        kind: ExternalEmbedKind::Youtube,
                        url: "https://youtube.com/watch?v=123".into(),
                        title: Some("Demo Video".into()),
                        description: None,
                        html: None,
                        caption: String::new(),
                    },
                ),
                (
                    "b-embed-figma",
                    BlockSpec::ExternalEmbed {
                        kind: ExternalEmbedKind::Figma,
                        url: "https://figma.com/file/abc".into(),
                        title: Some("Design Spec".into()),
                        description: None,
                        html: None,
                        caption: String::new(),
                    },
                ),
                (
                    "b-embed-gh",
                    BlockSpec::ExternalEmbed {
                        kind: ExternalEmbedKind::Github,
                        url: "https://github.com/toeverything/AFFiNE".into(),
                        title: Some("AFFiNE Repo".into()),
                        description: None,
                        html: None,
                        caption: String::new(),
                    },
                ),
                (
                    "b-embed-loom",
                    BlockSpec::ExternalEmbed {
                        kind: ExternalEmbedKind::Loom,
                        url: "https://loom.com/share/xyz".into(),
                        title: Some("Walkthrough".into()),
                        description: None,
                        html: None,
                        caption: String::new(),
                    },
                ),
                (
                    "b-embed-html",
                    BlockSpec::ExternalEmbed {
                        kind: ExternalEmbedKind::Html,
                        url: String::new(),
                        title: Some("HTML Widget".into()),
                        description: None,
                        html: Some("<div>Hello</div>".into()),
                        caption: String::new(),
                    },
                ),
                (
                    "b-embed-iframe",
                    BlockSpec::ExternalEmbed {
                        kind: ExternalEmbedKind::Iframe,
                        url: "https://example.com/embed".into(),
                        title: Some("Iframe Embed".into()),
                        description: None,
                        html: None,
                        caption: String::new(),
                    },
                ),
                (
                    "b-embed-web",
                    BlockSpec::ExternalEmbed {
                        kind: ExternalEmbedKind::Web,
                        url: "https://example.org".into(),
                        title: Some("Web Embed".into()),
                        description: None,
                        html: None,
                        caption: String::new(),
                    },
                ),
            ];

            for (i, (id, spec)) in note_specs.into_iter().enumerate() {
                page.add_block(id, spec, Some("b-note"), None, 10 + i as u64)
                    .unwrap();
            }
            // Add 2 additional raw BlockSuite flavours (`affine:data-view` and `affine:transcription`)
            // plus unknown custom property to reach 28 distinct flavours total.
            for (id, flavour) in [
                ("b-data-view", "affine:data-view"),
                ("b-transcription", "affine:transcription"),
            ] {
                let entries = vec![
                    (
                        "sys:id".to_string(),
                        SessionValue::Any(Any::String(id.into())),
                    ),
                    (
                        "sys:flavour".to_string(),
                        SessionValue::Any(Any::String(flavour.into())),
                    ),
                    (
                        "sys:version".to_string(),
                        SessionValue::Any(Any::Integer(1)),
                    ),
                    ("sys:children".to_string(), SessionValue::Array(Vec::new())),
                    (
                        "prop:customPreserve".to_string(),
                        SessionValue::Any(Any::String("lossless-ok".into())),
                    ),
                ];
                page.inner_mut()
                    .map_set(
                        &TypeTarget::Path(TypePath::root("blocks")),
                        id.to_string(),
                        SessionValue::Map(entries),
                    )
                    .unwrap();
                let children_target =
                    TypeTarget::Path(TypePath::root("blocks").key("b-note").key("sys:children"));
                let len = page.inner().read_array(&children_target).unwrap().len() as u64;
                page.inner_mut()
                    .array_insert(
                        &children_target,
                        len,
                        vec![SessionValue::Any(Any::String(id.into()))],
                    )
                    .unwrap();
            }
            page.set_block_prop(
                "b-embed-yt",
                "prop:customUnknownMeta",
                SessionValue::Any(Any::String("preserve-me".into())),
                99,
            )
            .unwrap();
        }

        // Replicate into a clean reader session so we can assert strictly 0 local writebacks.
        let v1_bytes = state
            .workspace
            .page(HOME_PAGE_ID)
            .unwrap()
            .encode_update_v1()
            .unwrap();
        let mut reader_state = DocState::new("all-28-reader", 702).unwrap();
        reader_state
            .workspace
            .create_page(HOME_PAGE_ID, "All 28 Flavours", 1_795_700_000_000)
            .unwrap();
        reader_state
            .workspace
            .ensure_page(HOME_PAGE_ID)
            .unwrap()
            .apply_remote_update_v1(&v1_bytes)
            .unwrap();

        let sv_before = reader_state
            .workspace
            .page(HOME_PAGE_ID)
            .unwrap()
            .encode_state_vector_v1()
            .unwrap();
        let update_before = reader_state
            .workspace
            .page(HOME_PAGE_ID)
            .unwrap()
            .encode_update_v1()
            .unwrap();

        let s = TestSession::open(1280, 900, PlaygroundTheme::Dark);
        s.set_doc(reader_state);
        for _ in 0..3 {
            let snap = s.frame();
            assert!(audit_frame_snapshot(&snap).is_empty());
        }

        let (sv_after, update_after, distinct_flavours, preserved_unknown, preserved_custom) =
            s.app.update(|cx| {
                s.window
                    .update(cx, |v, _, _| {
                        let page = v.document().workspace.page(HOME_PAGE_ID).unwrap();
                        let snap = v.page_snapshot().unwrap();
                        let flavours: std::collections::BTreeSet<String> = snap
                            .root
                            .as_ref()
                            .unwrap()
                            .walk()
                            .map(|n| n.flavour.clone())
                            .collect();
                        let yt_prop = snap
                            .block("b-embed-yt")
                            .and_then(|b| b.props.get("prop:customUnknownMeta"))
                            .and_then(|v| v.as_str())
                            .map(str::to_string);
                        let tx_prop = snap
                            .block("b-transcription")
                            .and_then(|b| b.props.get("prop:customPreserve"))
                            .and_then(|v| v.as_str())
                            .map(str::to_string);
                        (
                            page.encode_state_vector_v1().unwrap(),
                            page.encode_update_v1().unwrap(),
                            flavours.len(),
                            yt_prop,
                            tx_prop,
                        )
                    })
                    .unwrap()
            });

        assert_eq!(distinct_flavours, 28, "expected all 28 BlockSuite flavours");
        assert_eq!(
            sv_before, sv_after,
            "rendering 28 flavours must cause 0 writeback"
        );
        assert_eq!(
            update_before, update_after,
            "CRDT V1 snapshot must be byte-identical"
        );
        assert_eq!(preserved_unknown.as_deref(), Some("preserve-me"));
        assert_eq!(preserved_custom.as_deref(), Some("lossless-ok"));
    }

    #[test]
    fn external_embed_pointer_shield_and_overlay_occlusion_and_no_same_origin_sandbox() {
        // Verify static Web scripts never put allow-same-origin on user HTML iframes.
        let preview_js = include_str!("../web/preview-workers.js");
        assert!(
            preview_js.contains("iframe.setAttribute('sandbox', 'allow-scripts')"),
            "preview-workers.js must sandbox user HTML iframes with allow-scripts only"
        );
        assert!(
            !preview_js.contains("'allow-scripts allow-same-origin'")
                && !preview_js.contains("\"allow-scripts allow-same-origin\""),
            "preview-workers.js must never enable allow-same-origin"
        );

        let mut state = DocState::new("embed-shield", 703).unwrap();
        state
            .workspace
            .create_page(HOME_PAGE_ID, "Embed Shield", 1)
            .unwrap();
        {
            let page = state.workspace.ensure_page(HOME_PAGE_ID).unwrap();
            page.add_block(
                "root",
                BlockSpec::Page {
                    title: "Embed Shield".into(),
                },
                None,
                None,
                1,
            )
            .unwrap();
            page.add_block(
                "note",
                BlockSpec::Note { xywh: None },
                Some("root"),
                None,
                2,
            )
            .unwrap();
            page.add_block(
                "yt1",
                BlockSpec::ExternalEmbed {
                    kind: ExternalEmbedKind::Youtube,
                    url: "https://youtube.com/watch?v=abc".into(),
                    title: Some("Video".into()),
                    description: None,
                    html: None,
                    caption: String::new(),
                },
                Some("note"),
                None,
                3,
            )
            .unwrap();
        }
        let s = TestSession::open(1280, 800, PlaygroundTheme::Light);
        s.set_doc(state);
        let _ = s.frame();

        // Click selects real block (`block_selection`), Open invokes `open_url`, DocPanel shields.
        s.app.update(|cx| {
            s.window
                .update(cx, |v, win, cx| {
                    v.dispatch_overlay(
                        OverlayEvent::ExternalEmbedInteract {
                            block_id: "yt1".into(),
                            activate: false,
                        },
                        win,
                        cx,
                    );
                    assert_eq!(v.editor.block_selection, vec!["yt1".to_string()]);
                    assert!(v.editor.selection.is_none());
                    v.dispatch_overlay(
                        OverlayEvent::ExternalEmbedInteract {
                            block_id: "yt1".into(),
                            activate: true,
                        },
                        win,
                        cx,
                    );
                    assert_eq!(
                        v.last_opened_link_url.as_deref(),
                        Some("https://youtube.com/watch?v=abc")
                    );
                    v.set_doc_panel_tab(Some(DocPanelTab::Outline), cx);
                })
                .unwrap();
        });
        let _ = s.frame();
        let shielded = s.app.update(|cx| {
            s.window
                .update(cx, |v, _, _| v.flow.embeds_shielded)
                .unwrap()
        });
        assert!(
            shielded,
            "opening DocPanel must shield active external embeds"
        );
    }

    #[test]
    fn code_toolbar_toc_docinfo_surface_ref_group_and_table_undo_boundaries() {
        let mut state = DocState::new("embed-preview-features", 704).unwrap();
        state
            .workspace
            .create_page(HOME_PAGE_ID, "Workspace Guide", 1)
            .unwrap();
        {
            let page = state.workspace.ensure_page(HOME_PAGE_ID).unwrap();
            page.add_block(
                "root",
                BlockSpec::Page {
                    title: "Workspace Guide".into(),
                },
                None,
                None,
                1,
            )
            .unwrap();
            page.add_block("surf", BlockSpec::Surface, Some("root"), None, 2)
                .unwrap();
            page.add_surface_element(
                "surf",
                "sh-1",
                "a0",
                SurfaceElementSpec::Shape {
                    shape_type: "rect".into(),
                    xywh: "[10,10,120,60]".into(),
                    seed: 1,
                    filled: true,
                    text: Some("Node".into()),
                },
                3,
            )
            .unwrap();
            page.add_surface_element(
                "surf",
                "grp-1",
                "a1",
                SurfaceElementSpec::Group {
                    title: "Architecture Group".into(),
                    children: vec!["sh-1".into()],
                    seed: 7,
                },
                4,
            )
            .unwrap();
            page.add_block(
                "note",
                BlockSpec::Note { xywh: None },
                Some("root"),
                None,
                5,
            )
            .unwrap();
            page.add_block(
                "h1",
                BlockSpec::Paragraph {
                    paragraph_type: ParagraphType::H1,
                    text: "Overview".into(),
                },
                Some("note"),
                None,
                6,
            )
            .unwrap();
            page.add_block(
                "h2",
                BlockSpec::Paragraph {
                    paragraph_type: ParagraphType::H2,
                    text: "Diagrams".into(),
                },
                Some("note"),
                None,
                7,
            )
            .unwrap();
            page.add_block(
                "mmd",
                BlockSpec::Code {
                    language: Some("mermaid".into()),
                    text: "flowchart LR\n  A[Edit] --> B[Preview]".into(),
                    caption: String::new(),
                },
                Some("note"),
                None,
                8,
            )
            .unwrap();
            page.add_block(
                "sref-grp",
                BlockSpec::SurfaceRef {
                    reference: "grp-1".into(),
                    ref_flavour: "affine:surface".into(),
                    caption: String::new(),
                },
                Some("note"),
                None,
                9,
            )
            .unwrap();
            page.add_block(
                "tbl",
                BlockSpec::Table {
                    rows: vec![
                        vec!["R0C0".into(), "R0C1".into()],
                        vec!["R1C0".into(), "R1C1".into()],
                    ],
                },
                Some("note"),
                None,
                10,
            )
            .unwrap();
        }

        let s = TestSession::open(1280, 900, PlaygroundTheme::Light);
        s.set_doc(state);
        let _ = s.frame();

        // 1. TOC & DocInfo extraction
        s.app.update(|cx| {
            s.window
                .update(cx, |v, _, cx| {
                    let snap = v.page_snapshot().unwrap();
                    let headings = extract_toc_headings(&snap);
                    assert_eq!(headings.len(), 2);
                    assert_eq!(headings[0].text, "Overview");
                    assert_eq!(headings[1].level, 2);
                    let stats = compute_doc_stats(&snap, &v.page_titles);
                    assert_eq!(stats.headings, 2);
                    assert!(stats.words >= 4);
                    v.set_doc_panel_tab(Some(DocPanelTab::Info), cx);
                })
                .unwrap();
        });
        let info_snap = s.frame();
        assert!(info_snap.elements.contains_key("overlay.doc_panel"));
        assert!(
            info_snap
                .elements
                .contains_key("overlay.doc_panel.stat.headings")
        );

        // 2. Code block Wrap toggle (1 undo) + Preview toggle (0 writeback) + SurfaceRef Group title
        s.app.update(|cx| {
            s.window
                .update(cx, |v, win, cx| {
                    let layout = v.flow_layout().unwrap();
                    assert_eq!(
                        layout.block("sref-grp").unwrap().body.plain,
                        "Architecture Group"
                    );

                    v.dispatch_overlay(OverlayEvent::ToggleCodeWrap("mmd".into()), win, cx);
                    let wrap_after = match &v.page_snapshot().unwrap().block("mmd").unwrap().content
                    {
                        BlockContent::Code { wrap, .. } => *wrap,
                        _ => false,
                    };
                    assert!(wrap_after, "ToggleCodeWrap must set prop:wrap = true");
                    v.history(false, win, cx).unwrap();
                    let wrap_undone =
                        match &v.page_snapshot().unwrap().block("mmd").unwrap().content {
                            BlockContent::Code { wrap, .. } => *wrap,
                            _ => true,
                        };
                    assert!(!wrap_undone, "single undo must revert prop:wrap");

                    let sv_before = v
                        .document()
                        .workspace
                        .page(HOME_PAGE_ID)
                        .unwrap()
                        .encode_state_vector_v1()
                        .unwrap();
                    v.dispatch_overlay(OverlayEvent::ToggleCodePreview("mmd".into()), win, cx);
                    assert!(v.flow.code_preview_blocks.contains("mmd"));
                    let sv_after = v
                        .document()
                        .workspace
                        .page(HOME_PAGE_ID)
                        .unwrap()
                        .encode_state_vector_v1()
                        .unwrap();
                    assert_eq!(
                        sv_before, sv_after,
                        "Preview toggle must cause 0 CRDT writeback"
                    );
                })
                .unwrap();
        });

        // 3. Table row/column insert & delete (1 atomic undo) + same-cell click stop_capturing boundary
        s.app.update(|cx| {
        s.window
            .update(cx, |v, win, cx| {
                v.focus_table_cell("tbl".into(), "row-0".into(), "col-0".into(), None, win, cx);
                assert!(v.table_insert_row_after(win, cx));
                let rows_after_add = match &v.page_snapshot().unwrap().block("tbl").unwrap().content {
                    BlockContent::Table(t) => t.rows.len(),
                    _ => 0,
                };
                assert_eq!(rows_after_add, 3);
                v.history(false, win, cx).unwrap();
                let rows_after_undo = match &v.page_snapshot().unwrap().block("tbl").unwrap().content {
                    BlockContent::Table(t) => t.rows.len(),
                    _ => 0,
                };
                assert_eq!(rows_after_undo, 2);

                assert!(v.table_insert_column_after(win, cx));
                let cols_after_add = match &v.page_snapshot().unwrap().block("tbl").unwrap().content {
                    BlockContent::Table(t) => t.columns.len(),
                    _ => 0,
                };
                assert_eq!(cols_after_add, 3);
                v.history(false, win, cx).unwrap();

                // Same-cell click between two edits within 500ms must split undo steps.
                v.focus_table_cell("tbl".into(), "row-0".into(), "col-0".into(), None, win, cx);
                v.replace_text_in_range(None, "A", win, cx);
                v.focus_table_cell("tbl".into(), "row-0".into(), "col-0".into(), None, win, cx);
                v.replace_text_in_range(None, "B", win, cx);
                v.history(false, win, cx).unwrap();
                let text_after_one_undo = match &v.page_snapshot().unwrap().block("tbl").unwrap().content {
                    BlockContent::Table(t) => t.cells[&("row-0".into(), "col-0".into())].text.plain.clone(),
                    _ => String::new(),
                };
                assert!(
                    text_after_one_undo.contains('A') && !text_after_one_undo.contains('B'),
                    "same-cell cursor jump must call stop_capturing so undo reverts only 'B', got {text_after_one_undo:?}"
                );
            })
            .unwrap();
    });

        // 4. Edgeless mindmap clipboard paste (remaps IDs & parent links, 1-step atomic undo)
        s.app.update(|cx| {
            s.window
                .update(cx, |v, win, cx| {
                    v.set_mode(PlaygroundMode::Edgeless, win, cx);
                    let paste_json = serde_json::json!({
                        "surfaceElements": [
                            {
                                "id": "src-root",
                                "type": "shape",
                                "shapeType": "rect",
                                "xywh": "[100,100,140,48]",
                                "seed": 11,
                                "filled": true,
                                "text": { "delta": [{ "insert": "Root Topic" }] }
                            },
                            {
                                "id": "src-child",
                                "type": "shape",
                                "shapeType": "rect",
                                "xywh": "[300,100,140,48]",
                                "seed": 12,
                                "filled": true,
                                "text": { "delta": [{ "insert": "Branch A" }] }
                            },
                            {
                                "id": "src-mm",
                                "type": "mindmap",
                                "layoutType": 0,
                                "style": 1,
                                "children": {
                                    "type": "$blocksuite:internal:native$",
                                    "value": {
                                        "src-root": { "index": "a0" },
                                        "src-child": { "index": "a1", "parent": "src-root" }
                                    }
                                }
                            }
                        ]
                    });
                    let surface_len = |view: &PlaygroundView| -> usize {
                        view.page_snapshot()
                            .unwrap()
                            .root
                            .as_ref()
                            .unwrap()
                            .children
                            .iter()
                            .find_map(|c| match &c.content {
                                BlockContent::Surface { elements, .. } => Some(elements.len()),
                                _ => None,
                            })
                            .unwrap_or(0)
                    };
                    let before_elems = surface_len(v);
                    v.paste(
                        ui::ClipboardItem::new_string(paste_json.to_string()),
                        win,
                        cx,
                    );
                    assert_eq!(
                        surface_len(v),
                        before_elems + 3,
                        "pasting mindmap + 2 shapes must add 3 surface elements"
                    );
                    let after_snap = v.page_snapshot().unwrap();
                    let pasted_mm = after_snap
                        .root
                        .as_ref()
                        .unwrap()
                        .children
                        .iter()
                        .find_map(|c| match &c.content {
                            BlockContent::Surface { elements, .. } => elements.iter().find(|e| {
                                matches!(
                                    e.kind,
                                    blocksuite_playground_doc::read::SurfaceElementKind::Mindmap(_)
                                )
                            }),
                            _ => None,
                        })
                        .expect("pasted mindmap present");
                    if let blocksuite_playground_doc::read::SurfaceElementKind::Mindmap(mm) =
                        &pasted_mm.kind
                    {
                        assert_eq!(mm.nodes.len(), 2);
                        assert!(
                            !mm.nodes.contains_key("src-root"),
                            "pasted mindmap node ids must be remapped"
                        );
                        assert!(
                            mm.nodes.values().any(|n| n.parent.is_some()),
                            "child parent reference must be preserved after remapping"
                        );
                    }
                    // Single undo reverts the entire pasted mindmap + child shapes atomically.
                    v.history(false, win, cx).unwrap();
                    assert_eq!(surface_len(v), before_elems);
                })
                .unwrap();
        });
        let _ = s.frame();
    }

    #[test]
    fn native_shipping_view_installs_providers_and_narrow_320px_topbar_never_overlaps() {
        let s = TestSession::open(320, 640, PlaygroundTheme::Dark);
        assert!(crate::block_flow::has_math_preview_provider());
        assert!(crate::block_flow::has_pdf_page_provider());
        assert!(
            crate::block_flow::code_preview_supported(crate::block_flow::CodePreviewKind::Mermaid),
            "native shipping view must install real Merman Mermaid provider"
        );
        assert!(
            crate::block_flow::code_preview_supported(crate::block_flow::CodePreviewKind::Typst),
            "native shipping view must install real Typst provider"
        );
        assert!(
            !crate::block_flow::code_preview_supported(crate::block_flow::CodePreviewKind::Html),
            "native without a browser host must honestly report HTML preview unsupported"
        );
        assert!(matches!(
            crate::block_flow::query_code_preview_provider(
                crate::block_flow::CodePreviewKind::Mermaid,
                "flowchart LR\n  A[Start] --> B[End]",
                PlaygroundTheme::Light,
                2.0,
            ),
            Some(crate::block_flow::CodePreviewResult::Ready(_))
        ));
        assert!(matches!(
            crate::block_flow::query_code_preview_provider(
                crate::block_flow::CodePreviewKind::Typst,
                "= Hello Typst",
                PlaygroundTheme::Dark,
                2.0,
            ),
            Some(crate::block_flow::CodePreviewResult::Ready(_))
        ));

        let snap = s.frame();
        assert!(
            audit_frame_snapshot(&snap).is_empty(),
            "320px narrow topbar must have 0 audit violations: {:?}",
            audit_frame_snapshot(&snap)
        );
        let outline = snap.elements["chrome.doc_panel_toggle"].bounds;
        let switcher = snap.elements["chrome.mode_switcher"].bounds;
        assert!(
            outline.right() <= switcher.x,
            "320px compact Outline button ({outline:?}) must not overlap mode switcher ({switcher:?})"
        );
    }

    #[test]
    fn nested_table_row_col_mutations_preserve_legacy_rows_and_converge_to_replica() {
        let mut s1 = DocState::new("nested-tbl-1", 101).unwrap();
        s1.workspace.initialize_meta().unwrap();
        s1.workspace
            .create_page(HOME_PAGE_ID, "Nested Table", 1)
            .unwrap();
        let page = s1.workspace.page_mut(HOME_PAGE_ID).unwrap();
        let init_update = {
            page.add_block(
                "root",
                BlockSpec::Page {
                    title: "Nested Table".into(),
                },
                None,
                None,
                1,
            )
            .unwrap();
            page.add_block(
                "note",
                BlockSpec::Note { xywh: None },
                Some("root"),
                None,
                2,
            )
            .unwrap();
            page.add_raw_block(
                "tbl-legacy",
                "affine:table",
                1,
                vec![
                    (
                        "prop:rows".into(),
                        SessionValue::Map(vec![(
                            "r0".into(),
                            SessionValue::Map(vec![
                                ("rowId".into(), SessionValue::Any(Any::String("r0".into()))),
                                ("order".into(), SessionValue::Any(Any::String("a0".into()))),
                            ]),
                        )]),
                    ),
                    (
                        "prop:columns".into(),
                        SessionValue::Map(vec![(
                            "c0".into(),
                            SessionValue::Map(vec![
                                (
                                    "columnId".into(),
                                    SessionValue::Any(Any::String("c0".into())),
                                ),
                                ("order".into(), SessionValue::Any(Any::String("a0".into()))),
                            ]),
                        )]),
                    ),
                    (
                        "prop:cells".into(),
                        SessionValue::Map(vec![(
                            "r0:c0".into(),
                            SessionValue::Map(vec![(
                                "text".into(),
                                SessionValue::Text(vec![y_octo::TextDeltaOp::Insert {
                                    insert: y_octo::TextInsert::Text("old".into()),
                                    format: None,
                                }]),
                            )]),
                        )]),
                    ),
                ],
                Some("note"),
                None,
                3,
            )
            .unwrap();
            page.encode_update_v1().unwrap()
        };

        let mut replica =
            blocksuite_playground_doc::session::PageDocSession::new(HOME_PAGE_ID, 202).unwrap();
        replica.apply_remote_update_v1(&init_update).unwrap();

        let page = s1.workspace.page_mut(HOME_PAGE_ID).unwrap();
        let c1 = page
            .insert_table_row("tbl-legacy", Some("r0"), "r1", 10)
            .unwrap()
            .expect("insert row commit");
        replica.apply_remote_update_v1(&c1.update).unwrap();

        for snap in [
            page.read_page_snapshot().unwrap(),
            replica.read_page_snapshot().unwrap(),
        ] {
            let BlockContent::Table(t) = &snap.block("tbl-legacy").unwrap().content else {
                panic!("expected table");
            };
            let rids: Vec<&str> = t.rows.iter().map(|r| r.row_id.as_str()).collect();
            assert_eq!(rids, vec!["r0", "r1"]);
            assert_eq!(t.cells[&("r0".into(), "c0".into())].text.plain, "old");
        }

        let c2 = page
            .insert_table_column("tbl-legacy", Some("c0"), "c1", 20)
            .unwrap()
            .expect("insert col commit");
        replica.apply_remote_update_v1(&c2.update).unwrap();
        let c3 = page
            .delete_table_row("tbl-legacy", "r1", 30)
            .unwrap()
            .expect("delete row commit");
        replica.apply_remote_update_v1(&c3.update).unwrap();
        let c4 = page
            .delete_table_column("tbl-legacy", "c1", 40)
            .unwrap()
            .expect("delete col commit");
        replica.apply_remote_update_v1(&c4.update).unwrap();

        for snap in [
            page.read_page_snapshot().unwrap(),
            replica.read_page_snapshot().unwrap(),
        ] {
            let BlockContent::Table(t) = &snap.block("tbl-legacy").unwrap().content else {
                panic!("expected table");
            };
            assert_eq!(t.rows.len(), 1);
            assert_eq!(t.columns.len(), 1);
            assert_eq!(t.cells[&("r0".into(), "c0".into())].text.plain, "old");
        }
    }

    #[test]
    fn readonly_table_hides_toolbar_and_blocks_all_row_col_mutations() {
        let platform = HeadlessPlatform::new(1024, 720, 1.0);
        let app = Application::with_platform(platform.clone()).run_embedded(|cx| {
            register_bundled_fonts(cx).unwrap();
        });
        let window = app.update(|cx| {
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(0.0), px(0.0)),
                        size(px(1024.0), px(720.0)),
                    ))),
                    ..WindowOptions::default()
                },
                |_, cx| {
                    cx.new(|cx| {
                        PlaygroundView::with_options(
                            PlaygroundOptions {
                                page_readonly: true,
                                ..PlaygroundOptions::default()
                            },
                            cx,
                        )
                    })
                },
            )
            .unwrap()
        });
        let hw = platform.windows().into_iter().next().unwrap();

        let mut state = DocState::new("ro-tbl", 303).unwrap();
        state.workspace.initialize_meta().unwrap();
        state
            .workspace
            .create_page(HOME_PAGE_ID, "RO Table", 1)
            .unwrap();
        let page = state.workspace.page_mut(HOME_PAGE_ID).unwrap();
        page.add_block(
            "root",
            BlockSpec::Page {
                title: "RO Table".into(),
            },
            None,
            None,
            1,
        )
        .unwrap();
        page.add_block(
            "note",
            BlockSpec::Note { xywh: None },
            Some("root"),
            None,
            2,
        )
        .unwrap();
        page.add_block(
            "tbl",
            BlockSpec::Table {
                rows: vec![vec!["A".into(), "B".into()], vec!["C".into(), "D".into()]],
            },
            Some("note"),
            None,
            3,
        )
        .unwrap();

        app.update(|cx| {
            window
                .update(cx, |v, win, cx| {
                    v.set_document(state, cx);
                    v.focus_table_cell("tbl".into(), "row-0".into(), "col-0".into(), None, win, cx);
                    assert!(!v.table_insert_row_after(win, cx));
                    assert!(!v.table_delete_focused_row(win, cx));
                    assert!(!v.table_insert_column_after(win, cx));
                    assert!(!v.table_delete_focused_column(win, cx));
                })
                .unwrap();
        });
        hw.request_frame();
        platform.run_until_parked();
        let snap = app.update(|cx| {
            window
                .update(cx, |_, win, _| win.frame_snapshot().clone())
                .unwrap()
        });
        assert!(
            !snap.elements.contains_key("overlay.table_toolbar"),
            "readonly table must not render floating row/col toolbar"
        );
    }

    #[test]
    fn edgeless_web_lz_double_encoded_paste_same_ms_dedup_and_single_undo() {
        let s = TestSession::open(1024, 720, PlaygroundTheme::Light);
        let mut state = DocState::new("edg-web-paste", 404).unwrap();
        state.workspace.initialize_meta().unwrap();
        state
            .workspace
            .create_page(HOME_PAGE_ID, "Canvas", 1)
            .unwrap();
        let page = state.workspace.page_mut(HOME_PAGE_ID).unwrap();
        page.add_block(
            "root",
            BlockSpec::Page {
                title: "Canvas".into(),
            },
            None,
            None,
            1,
        )
        .unwrap();
        page.add_block("surf", BlockSpec::Surface, Some("root"), None, 2)
            .unwrap();

        let inner_surface_json = serde_json::json!({
            "elements": {
                "w-root": {
                    "id": "w-root",
                    "type": "shape",
                    "shapeType": "rect",
                    "xywh": "[50,50,120,44]",
                    "seed": 1,
                    "filled": true,
                    "text": { "delta": [{ "insert": "Web Root", "attributes": { "bold": true } }] }
                },
                "w-child": {
                    "id": "w-child",
                    "type": "shape",
                    "shapeType": "rect",
                    "xywh": "[240,50,120,44]",
                    "seed": 2,
                    "filled": true,
                    "text": { "delta": [{ "insert": "Web Child" }] }
                },
                "w-mm": {
                    "id": "w-mm",
                    "type": "mindmap",
                    "layoutType": 0,
                    "style": 2,
                    "children": {
                        "w-root": { "index": "a0" },
                        "w-child": { "index": "a1", "parent": "w-root" }
                    }
                }
            },
            "blocks": [
                {
                    "flavour": "affine:note",
                    "props": { "xywh": "[80,220,400,120]" },
                    "children": [
                        {
                            "flavour": "affine:paragraph",
                            "props": { "text": { "delta": [{ "insert": "Sticky note body" }] } }
                        }
                    ]
                }
            ]
        })
        .to_string();
        let outer_mime = serde_json::json!({
            "blocksuite/surface": inner_surface_json
        })
        .to_string();
        let lz_attr = crate::clipboard::encode_html_snapshot(&outer_mime);
        let web_html = format!("<div data-blocksuite-snapshot=\"{lz_attr}\"></div>");
        let clip_item = ui::ClipboardItem::new_string_with_json_metadata(
            String::new(),
            serde_json::json!({ "text/html": web_html }),
        );

        s.app.update(|cx| {
            s.window
                .update(cx, |v, win, cx| {
                    v.set_document(state, cx);
                    v.set_mode(PlaygroundMode::Edgeless, win, cx);

                    let count_items = |view: &PlaygroundView| -> (usize, usize) {
                        let snap = view.page_snapshot().unwrap();
                        let root = snap.root.as_ref().unwrap();
                        let surf = root
                            .children
                            .iter()
                            .find_map(|c| match &c.content {
                                BlockContent::Surface { elements, .. } => Some(elements.len()),
                                _ => None,
                            })
                            .unwrap_or(0);
                        let notes = root
                            .children
                            .iter()
                            .filter(|c| matches!(c.content, BlockContent::Note { .. }))
                            .count();
                        (surf, notes)
                    };

                    assert_eq!(count_items(v), (0, 0));
                    // Unrelated or schema-invalid JSON payloads must result in 0 writes.
                    for bad in [
                        r#"{"total":2,"elements":[{"name":"left-pad"}]}"#,
                        r#"{"surfaceElements":[{"type":"button","xywh":"[0,0,10,10]"}]}"#,
                        r#"{"surfaceElements":[{"type":"shape","xywh":[0,0,10,10]}]}"#,
                    ] {
                        v.paste(ui::ClipboardItem::new_string(bad.to_string()), win, cx);
                        assert_eq!(
                            count_items(v),
                            (0, 0),
                            "invalid or non-BlockSuite JSON must write 0 elements: {bad}"
                        );
                    }

                    // Two consecutive pastes at the exact same scheduler timestamp must never collide.
                    v.paste(clip_item.clone(), win, cx);
                    assert_eq!(count_items(v), (3, 1));
                    v.paste(clip_item.clone(), win, cx);
                    assert_eq!(count_items(v), (6, 2));

                    // One single Undo reverts the entire second paste (3 surface elements + 1 note).
                    v.history(false, win, cx).unwrap();
                    assert_eq!(count_items(v), (3, 1));
                    // Second Undo reverts the first paste completely.
                    v.history(false, win, cx).unwrap();
                    assert_eq!(count_items(v), (0, 0));
                })
                .unwrap();
        });
    }
}
