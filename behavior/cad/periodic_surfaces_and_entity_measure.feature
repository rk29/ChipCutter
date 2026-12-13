@cad @measurement
Feature: Periodic Conical and Toroidal Surfaces, Loop Re-Matching, Entity Measurement, and Advanced Transforms
  As a CNC Machinist
  I want periodic conical, toroidal, and filleted CAD parts to import and re-match loop and edge selections on reload, and measurement and orientation transforms to report exact edge, bore-to-face, and mesh distances
  So that complex curved housings remain associative across design revisions and align accurately on the machine

  @ignore
  Scenario: Importing periodic conical, toroidal, and filleted parts and reloading a revised STEP model re-matches loop and edge selections cleanly
    Given a torus-cone-fillet-housing 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-edge-deburring operation with a chamfer-mill cutter
    When I generate toolpaths for the setup
    And I reload a revised STEP model with shifted-loop-edge
    And I generate toolpaths for the setup
    Then periodic conical, toroidal, and filleted surfaces import cleanly with valid bounds
    And associative CAD reload re-matches the loop and edge selections without losing operation bindings

  @ignore
  Scenario: Measuring edge lengths, bore-to-face clearances, and snapped mesh distances and applying lay-flat, align-edge, and non-uniform scaling transforms preserves geometric accuracy
    Given a CAD model file saved on disk with generated dimensions
    When I measure the target CAD geometry with the measurement tool
    And I apply lay-flat face, align-edge axis, and non-uniform scaling transforms to the model
    Then the measurement tool reports the exact generated edge-length within tolerance
    And the measurement tool reports the exact generated bore-to-face within tolerance
    And the measurement tool reports the exact generated mesh-hit-distance within tolerance
    And the transformed model orientation and non-uniformly scaled bounds match the generated target dimensions within geometric tolerance
