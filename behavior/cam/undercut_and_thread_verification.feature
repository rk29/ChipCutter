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
    When I generate toolpaths for the setup
    And I run machined-part volumetric 3D stock simulation
    Then the lollipop deburring toolpath machines the underside overhang rims and removes measurable bevel material
    And volumetric stock simulation reports zero critical crashes or gouges

  Scenario: Auto-detected 3D edge deburring targets sharp upper edges while ignoring smooth fillets and vertical walls
    Given a machined-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-edge-deburring operation with a chamfer-mill cutter
    And the operation uses auto-detect-sharp-upper-edges
    When I generate toolpaths for the setup
    And I run machined-part volumetric 3D stock simulation
    Then the auto-detected 3D deburring toolpath cuts only sharp horizontal upper edges at the configured chamfer depth
    And volumetric stock simulation reports zero critical crashes or gouges

  Scenario: 3D lollipop undercut machining clips passes to preserve neck clearance beneath overhanging lips and enters in open air
    Given a sloped-overhanging-wall 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-undercut operation with a lollipop cutter
    And the operation uses positive-neck-clearance
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation
    Then the 3D lollipop undercut passes preserve neck clearance beneath the overhanging lip and enter and exit in open air
    And volumetric stock simulation carves the undercut cavity while preserving the overhanging roof
    And volumetric stock simulation reports zero critical crashes or gouges

  Scenario: Simulating a pre-drilled pilot hole followed by helical thread milling succeeds with zero gouge or reach diagnostics
    Given a machined-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a drilling operation with a twist-drill cutter
    And the operation uses pilot-hole-through-plate
    And a helical-thread-mill operation with a thread-mill cutter
    And the operation uses pre-drilled-internal-thread
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation
    Then volumetric stock simulation reports zero critical crashes or gouges
    And volumetric stock simulation reports zero flute-reach diagnostics for the thread milling operation

  Scenario: Simulating a thread mill plunging into solid stock or exceeding neck reach reports critical diagnostics
    Given a pure-2d setup with deep-rectangular-box stock
    And a helical-thread-mill operation with a thread-mill cutter
    And the operation uses thread-mill-fault-target
    When I configure a helical thread milling un-drilled plunge into solid stock
    And I run volumetric 3D stock simulation
    And I configure a helical thread milling over-depth pass exceeding cutter neck reach
    And I run volumetric 3D stock simulation
    Then volumetric stock simulation reports a critical unsafe plunge diagnostic
    And setup stock simulation reports a flute-reach diagnostic

  Scenario: Simulating an undercut slot or dovetail without a pre-slotted entry throat flags a critical neck collision
    Given a pure-2d setup with deep-rectangular-box stock
    And a slot-undercut operation with a slot-mill cutter
    And the operation uses missing-preslot-undercut
    And a dovetail operation with a dovetail-cutter cutter
    And the operation uses missing-preslot-undercut
    When I generate toolpaths for the setup
    And I run volumetric 3D stock simulation
    Then volumetric stock simulation reports critical neck-reach collision diagnostics
