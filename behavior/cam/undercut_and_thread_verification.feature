@cam @undercut @threading @simulation
Feature: Undercut Machining, 3D Deburring, and Thread Milling Verification
  As a CNC Machinist
  I want volumetric stock simulation to verify lollipop edge deburring, 3D undercut neck clearance, helical thread milling, and undercut pre-slot safety
  So that undercuts and threads machine cleanly without neck collisions, unsafe plunges, or missed edges

  Scenario: Lollipop 3D edge deburring machines underside overhang rims cleanly in volumetric stock simulation
    Given a overhang-flange 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-edge-deburring operation with a lollipop cutter
    And the operation uses underside-back-chamfer
    And stock simulation starts from the machined part solid
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the lollipop deburring toolpath machines the underside overhang rims and removes measurable bevel material
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: Auto-detected 3D edge deburring targets sharp upper edges while ignoring smooth fillets and vertical walls
    Given a machined-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-edge-deburring operation with a chamfer-mill cutter
    And the operation uses auto-detect-sharp-upper-edges
    And stock simulation starts from the machined part solid
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the auto-detected 3D deburring toolpath cuts only sharp horizontal upper edges at the configured chamfer depth
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: 3D lollipop undercut machining clips passes to preserve neck clearance beneath overhanging lips and enters in open air
    Given a sloped-overhanging-wall 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-undercut operation with a lollipop cutter
    And the operation uses positive-neck-clearance
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the 3D lollipop undercut passes preserve neck clearance beneath the overhanging lip
    And the 3D lollipop undercut passes enter and exit in open air
    And volumetric stock simulation carves the undercut cavity
    And volumetric stock simulation preserves the overhanging roof
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: Simulating a pre-drilled pilot hole followed by helical thread milling succeeds with zero gouge or reach diagnostics
    Given a machined-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a drilling operation with a twist-drill cutter
    And the operation uses pilot-hole-through-plate
    And a helical-thread-mill operation with a thread-mill cutter
    And the operation uses pre-drilled-internal-thread
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then volumetric stock simulation reports zero critical-crashes-or-gouges
    And volumetric stock simulation reports zero thread-mill-flute-reach-diagnostics

  Scenario: Simulating a thread mill plunging into solid stock without a pilot hole reports a critical unsafe-plunge diagnostic
    Given a pure-2d setup with deep-rectangular-box stock
    And a helical-thread-mill operation with a thread-mill cutter
    And the operation uses thread-mill-fault-target
    And a helical thread milling un-drilled-plunge-into-solid-stock fault target is configured
    And simulation engine is configured to volumetric-3d
    When I run stock simulation
    Then volumetric stock simulation reports critical unsafe-plunge diagnostic

  Scenario: Simulating a thread mill exceeding cutter neck reach reports a flute-reach diagnostic
    Given a pure-2d setup with deep-rectangular-box stock
    And a helical-thread-mill operation with a thread-mill cutter
    And the operation uses thread-mill-fault-target
    And a helical thread milling over-depth-exceeding-neck-reach fault target is configured
    And simulation engine is configured to volumetric-3d
    When I run stock simulation
    Then setup stock simulation reports any flute-reach diagnostic

  Scenario Outline: Simulating a <operation> without a pre-slotted entry throat flags a critical neck collision
    Given a pure-2d setup with deep-rectangular-box stock
    And a <operation> operation with a <cutter> cutter
    And the operation uses missing-preslot-undercut
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then volumetric stock simulation reports critical neck-reach-collision diagnostics

    Examples:
      | operation     | cutter          |
      | slot-undercut | slot-mill       |
      | dovetail      | dovetail-cutter |
