@cam @3d-surfacing @metrology
Feature: 3D Ball-Nose Surface Finishing Gouge Accuracy
  As a CNC Machinist
  I want 3D ball-nose finishing toolpaths to stay within the configured gouge tolerance
  So that finished curved surfaces are not overcut

  Scenario: Ball-nose 3D finishing stays within the configured gouge tolerance on a curved surface
    Given a curved-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-parallel operation with a ball-nose cutter
    And a model-silhouette boundary with tool-center
    And the operation uses positive-gouge-tolerance
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the maximum simulated gouge depth into the target surface does not exceed the configured gouge tolerance
