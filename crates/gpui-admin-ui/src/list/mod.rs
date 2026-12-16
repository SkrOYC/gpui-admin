//! Windowed list views (R5) binding `gpui-component`'s virtualized table to
//! [`gpui_admin_core::replica::Replica`] query entries.

pub mod delegate;

pub use delegate::{
    CellView, DEFAULT_OVERSCAN, DemandCallback, ListColumn, MemoizedWindow, ReplicaTableDelegate,
    RowView, WindowedTableModel,
};

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use gpui::{SharedString, px};
    use gpui_admin_core::provider::{
        FieldIdent, GetListResult, Query, Resource, Window as QueryWindow,
    };
    use gpui_admin_core::replica::{DriftError, QueryKey, Replica};

    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    struct MockRow {
        id: u64,
        name: String,
        status: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    #[allow(dead_code)]
    enum MockField {
        Id,
        Name,
        Status,
    }

    impl FieldIdent for MockField {
        const COUNT: usize = 3;

        fn index(self) -> usize {
            self as usize
        }

        fn name(self) -> &'static str {
            match self {
                Self::Id => "id",
                Self::Name => "name",
                Self::Status => "status",
            }
        }
    }

    struct MockRows;

    impl Resource for MockRows {
        const KEY: &'static str = "mock_rows";
        type Record = MockRow;
        type Id = u64;
        type Field = MockField;
        type CreatePayload = String;
    }

    fn mock_columns() -> Vec<ListColumn<MockRows>> {
        vec![
            ListColumn::new("id", "ID", px(80.0), |r: &MockRow| {
                SharedString::from(r.id.to_string())
            }),
            ListColumn::new("name", "Name", px(180.0), |r: &MockRow| {
                SharedString::from(r.name.clone())
            }),
            ListColumn::new("status", "Status", px(120.0), |r: &MockRow| {
                SharedString::from(r.status.clone())
            }),
        ]
    }

    fn make_row(idx: usize) -> MockRow {
        MockRow {
            id: idx as u64,
            name: format!("User {idx}"),
            status: "active".to_owned(),
        }
    }

    #[test]
    fn scroll_over_100k_rows_renders_placeholders_immediately_then_real_rows_on_settle() {
        const TOTAL: usize = 100_000;
        let replica = Arc::new(Mutex::new(Replica::<MockRows>::new(|r| r.id)));
        let key = QueryKey::from_query(&Query::new());

        // Seed initial window 0..50 with total = 100_000.
        {
            let mut guard = replica.lock().expect("lock");
            let tickets = guard.plan_demand(key.clone(), QueryWindow::Range { offset: 0, len: 50 });
            assert_eq!(tickets.len(), 1);
            let items = (0..50).map(make_row).collect();
            guard
                .complete_fetch(
                    &tickets[0],
                    Ok(GetListResult {
                        items,
                        total: Some(TOTAL),
                        next: None,
                        drifted: Vec::new(),
                    }),
                )
                .expect("complete initial fetch");
        }

        let mut model = WindowedTableModel::new(Arc::clone(&replica), key.clone(), mock_columns())
            .with_overscan(10);
        assert_eq!(model.rows_count(), TOTAL);

        // Scroll to an unloaded region far into the 100,000-row table.
        let visible = 50_000..50_040;
        let tickets = model.on_visible_rows_changed(visible.clone());
        assert_eq!(tickets.len(), 1);
        assert_eq!(
            tickets[0].window(),
            &QueryWindow::Range {
                offset: 49_990,
                len: 60,
            }
        );

        // Within the same frame (before fetch settles), every visible row renders placeholders.
        for row_ix in visible.clone() {
            assert!(matches!(model.row_view(row_ix), RowView::Loading));
            for col_ix in 0..3 {
                assert_eq!(model.cell_view(row_ix, col_ix), CellView::Placeholder);
            }
        }

        // Duplicate scroll callback while in-flight emits zero duplicate fetches.
        let dup_tickets = model.on_visible_rows_changed(visible.clone());
        assert!(dup_tickets.is_empty());

        // Settle the window fetch into the replica and notify the model.
        {
            let mut guard = replica.lock().expect("lock");
            let items = (49_990..50_050).map(make_row).collect();
            guard
                .complete_fetch(
                    &tickets[0],
                    Ok(GetListResult {
                        items,
                        total: Some(TOTAL),
                        next: None,
                        drifted: Vec::new(),
                    }),
                )
                .expect("complete scrolled fetch");
        }
        model.invalidate_view();

        // Real rows replace placeholders immediately after settlement.
        for row_ix in visible {
            assert!(matches!(model.row_view(row_ix), RowView::Loaded(_)));
            assert_eq!(
                model.cell_view(row_ix, 0),
                CellView::Value(SharedString::from(row_ix.to_string()))
            );
            assert_eq!(
                model.cell_view(row_ix, 1),
                CellView::Value(SharedString::from(format!("User {row_ix}")))
            );
            assert_eq!(
                model.cell_view(row_ix, 2),
                CellView::Value(SharedString::new_static("active"))
            );
        }
    }

    #[test]
    fn drifted_record_renders_one_contained_error_row_while_siblings_render_normally() {
        let replica = Arc::new(Mutex::new(Replica::<MockRows>::new(|r| r.id)));
        let key = QueryKey::from_query(&Query::new());

        {
            let mut guard = replica.lock().expect("lock");
            let tickets = guard.plan_demand(key.clone(), QueryWindow::Range { offset: 0, len: 3 });
            assert_eq!(tickets.len(), 1);
            guard.complete_fetch_with_drift(
                &tickets[0],
                vec![
                    (0, Ok(make_row(0))),
                    (
                        1,
                        Err(DriftError::on_field("status", "unexpected enum variant")),
                    ),
                    (2, Ok(make_row(2))),
                ],
                Some(3),
                None,
            );
        }

        let mut model = WindowedTableModel::new(Arc::clone(&replica), key, mock_columns());
        let tickets = model.on_visible_rows_changed(0..3);
        assert!(tickets.is_empty());

        // Sibling row 0 renders normally.
        assert!(matches!(model.row_view(0), RowView::Loaded(_)));
        assert_eq!(
            model.cell_view(0, 1),
            CellView::Value(SharedString::new_static("User 0"))
        );

        // Drifted row 1 renders exactly one bounded error row.
        assert!(matches!(model.row_view(1), RowView::Drifted(_)));
        assert_eq!(
            model.cell_view(1, 0),
            CellView::DriftError {
                field: Some("status".to_owned()),
                message: "unexpected enum variant".to_owned(),
            }
        );
        assert_eq!(model.cell_view(1, 1), CellView::DriftSpan);
        assert_eq!(model.cell_view(1, 2), CellView::DriftSpan);

        // Sibling row 2 renders normally.
        assert!(matches!(model.row_view(2), RowView::Loaded(_)));
        assert_eq!(
            model.cell_view(2, 1),
            CellView::Value(SharedString::new_static("User 2"))
        );
    }

    #[test]
    fn overlay_staging_and_rollback_refresh_memoized_view() {
        let replica = Arc::new(Mutex::new(Replica::<MockRows>::new(|r| r.id)));
        let key = QueryKey::from_query(&Query::new());

        {
            let mut guard = replica.lock().expect("lock");
            let tickets = guard.plan_demand(key.clone(), QueryWindow::Range { offset: 0, len: 2 });
            guard
                .complete_fetch(
                    &tickets[0],
                    Ok(GetListResult {
                        items: vec![make_row(0), make_row(1)],
                        total: Some(2),
                        next: None,
                        drifted: Vec::new(),
                    }),
                )
                .expect("complete fetch");
        }

        let mut model = WindowedTableModel::new(Arc::clone(&replica), key, mock_columns());
        let _ = model.on_visible_rows_changed(0..2);
        assert_eq!(
            model.cell_view(0, 1),
            CellView::Value(SharedString::new_static("User 0"))
        );

        // Stage optimistic overlay -> invalidation surfaces the staged value.
        {
            let mut guard = replica.lock().expect("lock");
            guard.stage_overlay(
                0,
                MockRow {
                    id: 0,
                    name: "User 0 (edited)".to_owned(),
                    status: "suspended".to_owned(),
                },
            );
        }
        model.invalidate_view();
        assert_eq!(
            model.cell_view(0, 1),
            CellView::Value(SharedString::new_static("User 0 (edited)"))
        );

        // Clear overlay (undo) -> server truth returns.
        {
            let mut guard = replica.lock().expect("lock");
            guard.clear_overlay(&0);
        }
        model.invalidate_view();
        assert_eq!(
            model.cell_view(0, 1),
            CellView::Value(SharedString::new_static("User 0"))
        );
    }
}
