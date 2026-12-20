@cad @measurement
Feature: Periodic Conical and Toroidal Surfaces, Loop Re-Matching, Entity Measurement, and Advanced Transforms
  As a CNC Machinist
  I want periodic conical, toroidal, and filleted CAD parts to import and re-match loop and edge selections on reload, and measurement and orientation transforms to report exact edge, bore-to-face, and mesh distances
  So that complex curved housings remain associative across design revisions and align accurately on the machine

  Scenario: Importing a periodic conical, toroidal, and filleted STEP housing produces finite analytic surfaces and matching bounds
    Given a torus-cone-fillet-housing STEP file on disk
    When I import the torus-cone-fillet-housing STEP file
    Then the imported periodic housing contains conical, toroidal, cylindrical, and planar surfaces with matching bounds

  Scenario: Reloading a revised periodic STEP housing re-matches shifted loop and edge selections without losing operation bindings
    Given a torus-cone-fillet-housing 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-edge-deburring operation with a chamfer-mill cutter
    And toolpaths have been generated for the setup
    When I reload a revised STEP model with shifted-loop-edge
    And I generate toolpaths for the setup
    Then associative CAD reload re-matches the loop and edge selections without losing operation bindings

  Scenario Outline: Measuring <metric> on a featured CAD block reports the exact target value within tolerance
    Given an imported featured STEP block for extended entity measurement
    When I measure the <metric> entity target with the measurement tool
    Then the measurement tool reports the exact generated <metric> within tolerance

    Examples:
      | metric            |
      | edge-length       |
      | bore-to-face      |
      | mesh-hit-distance |

  Scenario: Applying lay-flat, align-edge, and non-uniform scaling transforms preserves expected world bounds
    Given a variable "sx" with an arbitrary value between 1.15 and 1.35
    And a variable "sy" with an arbitrary value between 0.7 and 0.9
    And a variable "sz" with an arbitrary value between 1.4 and 1.7
    And a CAD model file saved on disk with generated dimensions
    When I apply lay-flat with align-edge and non-uniform scale $sx by $sy by $sz to the model
    Then the transformed model orientation and non-uniformly scaled bounds match the generated target dimensions within geometric tolerance
