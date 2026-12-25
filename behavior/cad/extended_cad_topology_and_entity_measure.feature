@cad @measurement
Feature: Extended CAD Topology Inspection and Single-or-Pair Entity Measurement
  As a CNC Machinist
  I want to inspect CAD model dimensions, surface topology, outward normals, inner hole loops, and measure individual or paired faces, edges, and vertices consistently across desktop, command-line, and automation interfaces
  So that I can verify imported part integrity and apply measured face heights directly to machining operations with full Undo support

  @ignore
  Scenario: Model inspection reports exact bounding dimensions and planar face count across imported parts
    Given a variable "w" with an arbitrary value between 28.0 and 58.0
    And a variable "d" with an arbitrary value between 20.0 and 44.0 that is not equal to $w
    And a variable "h" with an arbitrary value between 10.0 and 22.0 that is not equal to $d
    And a parametric-block 3D model of dimensions $w by $d by $h mm
    When I inspect the imported 3D model summary
    Then I expect that model size X is between $(w - 0.05) and $(w + 0.05) mm
    And I expect that model size Y is between $(d - 0.05) and $(d + 0.05) mm
    And I expect that model size Z is between $(h - 0.05) and $(h + 0.05) mm
    And I expect that model planar face count is >= 6

  @ignore
  Scenario: Extended surface topology inspection reports outward face normals, inner hole loops, and closed curved surface boundaries
    Given a bored-flange-and-curved-sleeve 3D model
    When I inspect the 3D model surface topology
    Then every inspected surface face reports an outward surface normal
    And I expect that top planar deck inner hole loop count is >= 1
    And the curved periodic sleeve reports a closed periodic surface boundary

  @ignore
  Scenario Outline: Single-entity measurement reports exact geometry for a <entity_kind> CAD target
    Given a prismatic-with-cylindrical-hole 3D model
    And a 3-axis setup with rectangular-box stock
    When I measure a single <entity_kind> entity on the 3D model
    Then the single-entity measurement reports exact <entity_kind> dimensions in work coordinates

    Examples:
      | entity_kind   |
      | planar-face   |
      | linear-edge   |
      | circular-edge |
      | model-vertex  |

  @ignore
  Scenario: Two-entity vertex measurement reports exact horizontal and vertical deltas in work coordinates
    Given a variable "span_x" with an arbitrary value between 18.0 and 40.0
    And a variable "span_z" with an arbitrary value between 6.0 and 16.0 that is not equal to $span_x
    And a stepped-block 3D model with vertex offset $span_x mm in X and $span_z mm in Z
    And a 3-axis setup with rectangular-box stock
    When I measure between the two reference vertices on the 3D model
    Then I expect that measured vertex delta X is between $(span_x - 0.05) and $(span_x + 0.05) mm
    And I expect that measured vertex delta Z is between $(span_z - 0.05) and $(span_z + 0.05) mm

  @ignore
  Scenario: Applying a measured planar face height updates the active operation bottom height
    Given a prismatic-pocket-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    When I apply the measured pocket floor face height to the active operation bottom height
    Then the active operation bottom height matches the measured pocket floor height within 0.05 mm

  @ignore
  Scenario: Undoing a measured operation bottom height update restores the previous operation bottom height
    Given a prismatic-pocket-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And the measured pocket floor face height has been applied to the active operation bottom height
    When I invoke Undo
    Then the active operation bottom height matches its previous bottom height within 0.05 mm

  @ignore
  Scenario Outline: Measuring a CAD entity with an invalid <fault> target is rejected with a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an invalid <fault> CAD entity measurement query
    Then the CAD entity measurement query is rejected with a <fault> error

    Examples:
      | fault           |
      | unknown-face-id |
      | unknown-edge-id |
