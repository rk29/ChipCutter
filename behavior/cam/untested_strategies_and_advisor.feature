@cam
Feature: Extended CAM Strategies, Undercut Presets, Thread Milling Options, and Machinability Advisor Fixes
  As a CNC Machinist
  I want 3D valley cleanup, parallel cross-pass and constant-cusp finishing, wrapped 4-axis rotary cuts, keyway and rail undercuts, left-hand metric thread milling, spot and simple drilling, modeled-face chamfering, angled facing, wear-compensated contours, multi-pass 3D deburring, and Machinability Advisor fixes to generate verified toolpaths
  So that every machining strategy and cutting-hazard remedy behaves predictably without crashes or target gouges

  Scenario: 3D pencil valley cleanup machines concave fillets left by a larger reference cutter with zero target gouges
    Given a filleted-pocket-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-pencil operation with a smaller-ball-nose cutter
    And the operation uses pencil-valley-cleanup-from-reference
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the 3D pencil valley cleanup toolpath traces concave fillet valleys below the top surface
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: 3D parallel cross-pass with slope bounds emits orthogonal one-way climb passes
    Given a stepped-sloped-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-parallel operation with a ball-nose cutter
    And the operation uses parallel-cross-pass-one-way-climb-slope
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the 3D parallel cross-pass operation emits orthogonal one-way climb passes with rapid resets
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: 3D scallop constant-cusp inside-out finishing emits concentric passes expanding radially outward
    Given a stepped-sloped-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-scallop operation with a ball-nose cutter
    And the operation uses scallop-constant-cusp-inside-out
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the 3D scallop constant-cusp operation emits concentric passes expanding radially outward
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: Wrapped 4-axis rotary toolpath generation wraps a 2D sketch around cylindrical stock with zero rotary collisions
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-wrap operation with a flat-endmill cutter
    And the operation uses wrapped-cylindrical-sketch-pocket
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the wrapped 4-axis rotary toolpath maps the 2D sketch onto the cylindrical radius and angular span
    And 4th-axis-rotary stock simulation reports zero collisions

  Scenario: Keyway undercut enters and retracts exclusively at the entry bore center
    Given a pure-2d setup with deep-rectangular-box stock
    And a slot-undercut operation with a slot-mill cutter
    And the operation uses keyway-entry-bore-center
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the keyway undercut enters and retracts exclusively at the entry bore center
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: Side-groove undercut enters past the stock boundary in open air
    Given a pure-2d setup with deep-rectangular-box stock
    And a slot-undercut operation with a slot-mill cutter
    And the operation uses side-groove-undercut
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the side-groove undercut enters past the stock boundary in open air
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: External dovetail rail undercut enters past the stock boundary in open air
    Given a pure-2d setup with deep-rectangular-box stock
    And a dovetail operation with a dovetail-cutter cutter
    And the operation uses external-dovetail-rail
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the external dovetail rail enters past the stock boundary in open air
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: Left-hand conventional multi-pass helical thread milling with spring passes uses standard metric thread geometry
    Given a threaded-bore-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a helical-thread-mill operation with a thread-mill cutter
    And the operation uses left-hand-multi-pass-spring-metric-thread
    When I generate toolpaths for the setup
    And I post G-code for the setup
    Then the left-hand thread milling toolpath emits multi-pass conventional helical cuts and spring passes matching the standard metric thread lookup
    And the native-helical thread milling G-code emits valid helical passes within line-length limits

  Scenario: Angled one-way climb face-mill facing emits cutting passes across the top face
    Given a beveled-edge prismatic plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a face-mill cutter
    And the facing operation uses angled one-way climb passes
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the angled face-mill facing toolpath emits cutting passes across the top face
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario Outline: Margin hole drilling emits the configured <cycle> canned cycle
    Given a beveled-edge prismatic plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a <cutter> cutter
    And the margin hole drilling operation uses <cycle>
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the margin hole drilling toolpath emits the <cycle> canned cycle
    And setup stock simulation reports zero critical-crashes-or-gouges

    Examples:
      | cutter      | cycle                 |
      | spot-drill  | spot-drill-with-dwell |
      | twist-drill | simple-drill          |
      | twist-drill | decreasing-peck       |

  Scenario: Auto-by-tool hole dispatch with a flat endmill emits helical bore arc moves
    Given a beveled-edge prismatic plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a drilling operation with a flat-endmill cutter
    And the margin hole uses auto-by-tool helical bore dispatch
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the auto-by-tool hole operation emits helical bore arc moves
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Modeled-face edge chamfering traces the beveled 45-degree planar face
    Given a beveled-edge prismatic plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a edge-chamfer operation with a chamfer-mill cutter
    And the edge chamfer targets the modeled 45-degree beveled face
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the modeled-face chamfer emits cutting passes along the beveled face
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Compensated curve trace cuts along an open margin line with left-climb compensation
    Given a beveled-edge prismatic plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a curve-trace operation with a chamfer-mill cutter
    And the curve trace follows an open margin line with left-climb compensation
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the compensated curve trace emits cutting passes along the open line
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Spiral-ramp wear-compensated 2D contour emits cutter wear compensation and continuous spiral descent
    Given a beveled-edge prismatic plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-contour operation with a flat-endmill cutter
    And the 2D contour uses continuous spiral ramp with wear compensation
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the 2D contour emits cutter wear compensation and continuous spiral descent
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario Outline: Machinability Advisor detects <hazard> with a recommended fix
    Given a pure-2d setup with deep-rectangular-box stock
    And a <op> operation with a flat-endmill cutter
    And the operation is configured to trigger the <hazard> advisor hazard
    When I run the Machinability Advisor on the setup
    Then the Machinability Advisor flags <hazard> with a recommended fix

    Examples:
      | op        | hazard                   |
      | 2d-pocket | tool-deflection-snap     |
      | 2d-pocket | thin-chip-rubbing        |
      | 2d-pocket | chipload-overload        |
      | facing    | slow-open-air-plunge     |
      | 2d-pocket | preset-material-mismatch |

  Scenario Outline: Applying recommended Machinability Advisor fixes resolves <hazard>
    Given a pure-2d setup with deep-rectangular-box stock
    And a <op> operation with a flat-endmill cutter
    And the operation is configured to trigger the <hazard> advisor hazard
    And the Machinability Advisor has evaluated the setup
    When I apply the recommended Machinability Advisor fixes
    Then applying the recommended Machinability Advisor fixes resolves <hazard>

    Examples:
      | op        | hazard                   |
      | 2d-pocket | tool-deflection-snap     |
      | 2d-pocket | thin-chip-rubbing        |
      | 2d-pocket | chipload-overload        |
      | facing    | slow-open-air-plunge     |
      | 2d-pocket | preset-material-mismatch |

  Scenario: 3D edge deburring multi-pass spring passes with edge extensions emit extended spring passes
    Given a stepped-shelf-wall 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-edge-deburring operation with a chamfer-mill cutter
    And the operation uses multi-pass-spring-deburr-extensions
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the 3D edge deburring operation emits extended multi-pass spring passes
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: Cusp-driven 3D undercut clearing emits multiple Z levels with horizontal lead-out retracts
    Given a stepped-shelf-wall 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-undercut operation with a lollipop cutter
    And the operation uses cusp-driven-undercut-leadout-clearance
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the 3D undercut operation maintains cusp height across multiple Z levels with horizontal lead-out retracts
    And volumetric stock simulation reports zero critical-crashes-or-gouges
