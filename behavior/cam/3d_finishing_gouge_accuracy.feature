@cam @3d-surfacing @metrology
Feature: 3D Ball-Nose Surface Finishing Gouge Accuracy
  As a CNC Machinist
  I want 3D ball-nose finishing toolpaths to stay within the configured gouge tolerance
  So that finished curved surfaces are not overcut

  Scenario: Ball-nose 3D finishing stays within the configured gouge tolerance on a curved surface
    Given a setup with a curved 3D part surface
    And a ball-nose 3D finishing operation configured with a positive gouge tolerance
    When I generate toolpaths for the setup
    And I run stock simulation for the setup
    Then the maximum simulated gouge depth into the target surface does not exceed the configured gouge tolerance
