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
    When I generate toolpaths for the setup
    And I run volumetric-3d stock simulation
    Then the 3D pencil valley cleanup toolpath traces concave fillet valleys cleanly
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: 3D parallel cross-pass with slope bounds and 3D scallop constant-cusp inside-out finishing produce clean gouge-free passes
    Given a stepped-sloped-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-parallel operation with a ball-nose cutter
    And the operation uses parallel-cross-pass-one-way-climb-slope
    And a 3d-scallop operation with a ball-nose cutter
    And the operation uses scallop-constant-cusp-inside-out
    When I generate toolpaths for the setup
    And I run volumetric-3d stock simulation
    Then the 3D parallel cross-pass and 3D scallop constant-cusp operations honor their cut direction, slope bounds, and inside-out ordering
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: Wrapped 4-axis rotary toolpath generation wraps a 2D sketch around cylindrical stock with zero rotary collisions
    Given a rotary-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-wrap operation with a flat-endmill cutter
    And the operation uses wrapped-cylindrical-sketch-pocket
    When I generate toolpaths for the setup
    And I run 4th-axis-rotary stock simulation
    Then the wrapped 4-axis rotary toolpath maps the 2D sketch accurately around the cylindrical surface
    And 4th-axis-rotary stock simulation reports zero collisions

  Scenario: Keyway, side-groove, and external dovetail rail undercut strategies machine cleanly with standard presets
    Given a pure-2d setup with deep-rectangular-box stock
    And a slot-undercut operation with a slot-mill cutter
    And the operation uses keyway-entry-bore-center
    And a slot-undercut operation with a slot-mill cutter
    And the operation uses side-groove-undercut
    And a dovetail operation with a dovetail-cutter cutter
    And the operation uses external-dovetail-rail
    When I generate toolpaths for the setup
    And I run volumetric-3d stock simulation
    Then the keyway, side-groove, and external dovetail rail toolpaths enter safely and machine their target profiles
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

  Scenario: Spot drilling with dwell, simple drilling, auto-by-tool hole dispatch, modeled-face chamfering, angled face-mill facing, and spiral-ramp wear-compensated contour generate valid toolpaths
    Given a beveled-edge prismatic plate 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a face-mill cutter
    And the facing operation uses angled one-way climb passes
    And a drilling operation with a spot-drill cutter
    And the spot drill targets margin holes paired with simple drill, decreasing peck, and auto-by-tool helical bore operations
    And a edge-chamfer operation with a chamfer-mill cutter
    And the modeled-face chamfer is paired with compensated curve trace and spiral-ramp wear-compensated contour operations
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the facing, drilling, modeled-face chamfer, and spiral-ramp wear-compensated contour operations emit their configured cutting passes
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario: Machinability Advisor detects tool deflection, thin-chip rubbing, chipload overload, and slow open-air plunges and applies recommended fixes
    Given a pure-2d setup with deep-rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the operation uses deflection-rubbing-chipload-and-plunge-hazards
    When I run the Machinability Advisor on the setup
    And I apply the recommended Machinability Advisor fixes
    Then the Machinability Advisor detects tool deflection, thin-chip rubbing, chipload overload, and slow open-air plunge hazards
    And applying the recommended Machinability Advisor fixes resolves the detected cutting hazards

  Scenario: 3D edge deburring multi-pass spring passes with edge extensions and cusp-driven 3D undercut clearing with lead-out clearance machine cleanly
    Given a stepped-shelf-wall 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-edge-deburring operation with a chamfer-mill cutter
    And the operation uses multi-pass-spring-deburr-extensions
    And a 3d-undercut operation with a lollipop cutter
    And the operation uses cusp-driven-undercut-leadout-clearance
    When I generate toolpaths for the setup
    And I run volumetric-3d stock simulation
    Then the 3D edge deburring operation emits extended multi-pass spring passes and the 3D undercut operation maintains cusp height with clear lead-out retracts
    And volumetric stock simulation reports zero critical-crashes-or-gouges
