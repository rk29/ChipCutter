#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cad::BodyId;
use chip_cam::{
    BoxAnchor27, FixtureBody, FixtureKind, FixturePlatePin, FixturePlatePreset, GridCoord,
    Operation, OperationKind, OperationStatus, PinWcsZDatum, RotaryAxisKind, RotaryConfig,
    RotaryDriveMode, SetupHeights, StockAxis, StockConfig, StockTransform, WcsConfig,
    WcsOriginMode, WorkOffsetSlot,
};
use chip_math::ParamLength;

use crate::{
    ProjectDocument, ProjectSession,
    commands::{CommandError as ErrKind, CommandOutcome as Out, ProjectCommand as Cmd},
};

fn three_setup_carryover_session() -> ProjectSession {
    let mut s = ProjectSession::new(ProjectDocument::new("D1 Setup Config"));
    s.execute(Cmd::AddSetup {
        name: Some("Op 2".into()),
        work_offset: None,
        explicit_id: Some("setup_2".into()),
        post_profile: None,
        post_profile_file: None,
    })
    .unwrap();
    s.execute(Cmd::AddSetup {
        name: Some("Op 3".into()),
        work_offset: None,
        explicit_id: Some("setup_3".into()),
        post_profile: None,
        post_profile_file: None,
    })
    .unwrap();
    s.execute(Cmd::AddSetup {
        name: Some("Independent".into()),
        work_offset: None,
        explicit_id: Some("setup_ind".into()),
        post_profile: None,
        post_profile_file: None,
    })
    .unwrap();
    let (mut doc, hist) = s.into_parts();
    {
        doc.setups[1].carryover_from_setup_id = Some("setup_1".into());
        doc.setups[2].carryover_from_setup_id = Some("setup_2".into());
        for st in &mut doc.setups {
            let mut op = Operation::new(format!("op_{}", st.id), "Face", OperationKind::Facing);
            op.runtime_status = OperationStatus::Clean;
            st.operations.push(op);
        }
    }
    let mut s = ProjectSession::from_parts(doc, hist);
    s.clear_history();
    s
}

#[test]
fn configure_setup_stock_validates_all_modes_skips_noop_and_dirties_carryover_transitively() {
    let mut s = three_setup_carryover_session();
    let before = s.doc().clone();

    assert_eq!(
        s.execute(Cmd::ConfigureSetupStock {
            setup_idx: 0,
            stock: None,
            stock_transform: None,
        }),
        Err(ErrKind::EmptyUpdate {
            command: "ConfigureSetupStock"
        })
    );
    assert!(matches!(
        s.execute(Cmd::ConfigureSetupStock {
            setup_idx: 0,
            stock: Some(StockConfig::FixedCylinder {
                axis: StockAxis::X,
                diameter: ParamLength::from_mm(0.0),
                length: ParamLength::from_mm(50.0),
                axial_top_offset: ParamLength::from_mm(0.0),
            }),
            stock_transform: None,
        }),
        Err(ErrKind::InvalidStockConfig { .. })
    ));
    assert!(matches!(
        s.execute(Cmd::ConfigureSetupStock {
            setup_idx: 0,
            stock: Some(StockConfig::RelativeCylinder {
                axis: StockAxis::Z,
                radial_offset: ParamLength::from_mm(-1.0),
                top_offset: ParamLength::from_mm(0.0),
                bottom_offset: ParamLength::from_mm(0.0),
            }),
            stock_transform: None,
        }),
        Err(ErrKind::InvalidStockConfig { .. })
    ));
    assert!(matches!(
        s.execute(Cmd::ConfigureSetupStock {
            setup_idx: 0,
            stock: None,
            stock_transform: Some(StockTransform::with_euler_deg(
                [f64::NAN, 0.0, 0.0],
                [0.0; 3]
            )),
        }),
        Err(ErrKind::NonFiniteCoordinate { .. })
    ));
    assert_eq!(s.undo_len(), 0);
    assert_eq!(s.doc().setups, before.setups);

    let cur_stock = s.doc().setups[0].stock.clone();
    assert_eq!(
        s.execute(Cmd::ConfigureSetupStock {
            setup_idx: 0,
            stock: Some(cur_stock),
            stock_transform: None,
        })
        .unwrap(),
        Out::SetupStockConfigured {
            setup_idx: 0,
            setup_id: "setup_1".into(),
            changed: false,
            invalidated_setup_ids: vec![],
            invalidated_op_ids: vec![],
        }
    );
    assert_eq!(s.undo_len(), 0);

    let new_stock = StockConfig::RelativeCylinder {
        axis: StockAxis::X,
        radial_offset: ParamLength::from_mm(2.5),
        top_offset: ParamLength::from_mm(1.0),
        bottom_offset: ParamLength::from_mm(0.5),
    };
    let new_tr = StockTransform::with_euler_deg([0.0, 0.0, 15.0], [1.0, 2.0, 0.0]);
    let out = s
        .execute(Cmd::ConfigureSetupStock {
            setup_idx: 0,
            stock: Some(new_stock.clone()),
            stock_transform: Some(new_tr),
        })
        .unwrap();
    assert_eq!(
        out,
        Out::SetupStockConfigured {
            setup_idx: 0,
            setup_id: "setup_1".into(),
            changed: true,
            invalidated_setup_ids: vec!["setup_1".into(), "setup_2".into(), "setup_3".into()],
            invalidated_op_ids: vec![
                "op_setup_1".into(),
                "op_setup_2".into(),
                "op_setup_3".into()
            ],
        }
    );
    assert_eq!(s.doc().setups[0].stock, new_stock);
    assert_eq!(s.doc().setups[0].stock_transform, new_tr);
    assert_eq!(
        s.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        s.doc().setups[3].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(s.undo_len(), 1);
    assert!(s.undo().is_some());
    assert_eq!(s.doc().setups[0].stock, before.setups[0].stock);
}

#[test]
fn configure_setup_wcs_validates_fixture_pin_and_preserves_clean_on_probe_macro_only() {
    let mut s = three_setup_carryover_session();
    let mut plate =
        FixtureBody::default_fixture_plate("plate_1", "Plate", FixturePlatePreset::SmwMetric20mm);
    if let FixtureKind::FixturePlate { pins, .. } = &mut plate.kind {
        pins.push(FixturePlatePin::new(
            "pin_a",
            "Ref Pin A",
            GridCoord { col: 0, row: 0 },
            6.0,
            12.0,
            true,
        ));
    }
    {
        let (mut doc, hist) = s.into_parts();
        doc.setups[0].fixtures.push(plate);
        s = ProjectSession::from_parts(doc, hist);
    }
    s.clear_history();

    let bad_wcs = WcsConfig {
        origin: WcsOriginMode::FixtureDatumPin {
            fixture_id: "plate_1".into(),
            pin_id: "missing_pin".into(),
            z_datum: PinWcsZDatum::StockTop,
        },
        ..WcsConfig::default()
    };
    assert_eq!(
        s.execute(Cmd::ConfigureSetupWcs {
            setup_idx: 0,
            wcs_slot: None,
            wcs: Some(Box::new(bad_wcs)),
            heights: None,
            emit_probe_datum_macro: None,
        }),
        Err(ErrKind::FixturePinNotFound {
            setup_id: "setup_1".into(),
            fixture_id: "plate_1".into(),
            pin_id: "missing_pin".into(),
        })
    );
    assert_eq!(s.undo_len(), 0);

    let probe_out = s
        .execute(Cmd::ConfigureSetupWcs {
            setup_idx: 0,
            wcs_slot: None,
            wcs: None,
            heights: None,
            emit_probe_datum_macro: Some(true),
        })
        .unwrap();
    assert_eq!(
        probe_out,
        Out::SetupWcsConfigured {
            setup_idx: 0,
            setup_id: "setup_1".into(),
            wcs_slot: WorkOffsetSlot::G54,
            changed: true,
            invalidated_setup_ids: vec![],
            invalidated_op_ids: vec![],
        }
    );
    assert!(s.doc().setups[0].emit_probe_datum_macro);
    assert_eq!(
        s.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );

    let good_wcs = WcsConfig {
        origin: WcsOriginMode::FixtureDatumPin {
            fixture_id: "plate_1".into(),
            pin_id: "pin_a".into(),
            z_datum: PinWcsZDatum::PlateTop,
        },
        ..WcsConfig::default()
    };
    let mut h = SetupHeights::default();
    h.clearance.offset = ParamLength::from_mm(15.0);
    let out = s
        .execute(Cmd::ConfigureSetupWcs {
            setup_idx: 0,
            wcs_slot: Some(WorkOffsetSlot::G55),
            wcs: Some(Box::new(good_wcs)),
            heights: Some(h),
            emit_probe_datum_macro: None,
        })
        .unwrap();
    assert!(matches!(
        out,
        Out::SetupWcsConfigured {
            wcs_slot: WorkOffsetSlot::G55,
            changed: true,
            ref invalidated_setup_ids,
            ..
        } if invalidated_setup_ids == &["setup_1", "setup_2", "setup_3"]
    ));
    assert_eq!(
        s.doc().setups[3].operations[0].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn configure_rotary_post_target_bodies_and_carryover_cycles() {
    let mut s = three_setup_carryover_session();

    assert_eq!(
        s.execute(Cmd::SetSetupPostProfile {
            setup_idx: 0,
            post_profile: "   ".into(),
            post_profile_file: None,
        }),
        Err(ErrKind::EmptyName {
            entity: "post profile"
        })
    );
    let post_out = s
        .execute(Cmd::SetSetupPostProfile {
            setup_idx: 0,
            post_profile: "  linuxcnc  ".into(),
            post_profile_file: None,
        })
        .unwrap();
    assert_eq!(
        post_out,
        Out::SetupPostProfileUpdated {
            setup_idx: 0,
            setup_id: "setup_1".into(),
            old_post_profile: "grbl".into(),
            new_post_profile: "linuxcnc".into(),
            changed: true,
        }
    );
    assert_eq!(
        s.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );

    let bad_rot = RotaryConfig {
        chuck_diameter: ParamLength::from_mm(0.0),
        ..RotaryConfig::default()
    };
    assert!(matches!(
        s.execute(Cmd::ConfigureSetupRotary {
            setup_idx: 0,
            rotary: bad_rot,
        }),
        Err(ErrKind::InvalidRotaryConfig { .. })
    ));
    let sim_rot = RotaryConfig {
        mode: RotaryDriveMode::Simultaneous4Axis,
        axis: RotaryAxisKind::YAxis,
        ..RotaryConfig::default()
    };
    let rot_out = s
        .execute(Cmd::ConfigureSetupRotary {
            setup_idx: 0,
            rotary: sim_rot.clone(),
        })
        .unwrap();
    assert!(matches!(
        rot_out,
        Out::SetupRotaryConfigured {
            mode: RotaryDriveMode::Simultaneous4Axis,
            changed: true,
            ref invalidated_setup_ids,
            ..
        } if invalidated_setup_ids == &["setup_1", "setup_2", "setup_3"]
    ));
    assert_eq!(s.doc().setups[0].rotary, sim_rot);

    let tb_out = s
        .execute(Cmd::SetSetupTargetBodies {
            setup_idx: 3,
            target_bodies: vec![BodyId(3), BodyId(1), BodyId(3)],
        })
        .unwrap();
    assert_eq!(
        tb_out,
        Out::SetupTargetBodiesUpdated {
            setup_idx: 3,
            setup_id: "setup_ind".into(),
            target_bodies: vec![BodyId(1), BodyId(3)],
            changed: true,
            invalidated_setup_ids: vec!["setup_ind".into()],
            invalidated_op_ids: vec!["op_setup_ind".into()],
        }
    );
    let undo_before = s.undo_len();
    assert!(matches!(
        s.execute(Cmd::SetSetupTargetBodies {
            setup_idx: 3,
            target_bodies: vec![BodyId(3), BodyId(1)],
        })
        .unwrap(),
        Out::SetupTargetBodiesUpdated { changed: false, .. }
    ));
    assert_eq!(s.undo_len(), undo_before);

    assert_eq!(
        s.execute(Cmd::SetSetupCarryover {
            setup_idx: 0,
            carryover_from_setup_id: Some("nope".into()),
        }),
        Err(ErrKind::UnknownSetupId {
            setup_id: "nope".into()
        })
    );
    assert_eq!(
        s.execute(Cmd::SetSetupCarryover {
            setup_idx: 0,
            carryover_from_setup_id: Some("setup_1".into()),
        }),
        Err(ErrKind::CarryoverCycle {
            setup_id: "setup_1".into(),
            source_setup_id: "setup_1".into(),
        })
    );
    assert_eq!(
        s.execute(Cmd::SetSetupCarryover {
            setup_idx: 0,
            carryover_from_setup_id: Some("setup_3".into()),
        }),
        Err(ErrKind::CarryoverCycle {
            setup_id: "setup_1".into(),
            source_setup_id: "setup_3".into(),
        })
    );
    let co_out = s
        .execute(Cmd::SetSetupCarryover {
            setup_idx: 3,
            carryover_from_setup_id: Some("setup_3".into()),
        })
        .unwrap();
    assert!(matches!(
        co_out,
        Out::SetupCarryoverUpdated {
            carryover_from_setup_id: Some(ref src),
            changed: true,
            ..
        } if src == "setup_3"
    ));
    assert!(s.undo().is_some());
    assert_eq!(s.doc().setups[3].carryover_from_setup_id, None);

    let wcs_anchor = WcsConfig {
        origin: WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        },
        ..WcsConfig::default()
    };
    assert!(
        s.execute(Cmd::ConfigureSetupWcs {
            setup_idx: 3,
            wcs_slot: None,
            wcs: Some(Box::new(wcs_anchor)),
            heights: None,
            emit_probe_datum_macro: None,
        })
        .is_ok()
    );
}
