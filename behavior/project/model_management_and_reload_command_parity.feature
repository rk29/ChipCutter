@ignore @project @cad
Feature: Model Management and Associative CAD Reload Command Parity
  As a CNC Machinist
  I want adding, removing, transforming, updating metadata for, and associatively reloading CAD models to enforce collision-free identifiers, complete fixture and pattern reference cleanup, carryover invalidation, strict re-selection rejection, and Undo parity across desktop, command-line, and automation interfaces
  So that multi-model setups stay consistent and revised CAD files never leave dangling fixtures, patterns, or stale toolpaths

  Scenario: Adding a part model after deleting an earlier model allocates a unique identifier and flags carryover operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    And an auxiliary part model has been added and removed from the project
    When I add a new auxiliary part model to the project
    Then the project contains two part models with distinct identifiers
    And the first setup facing operation is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

  Scenario: Removing a referenced model prunes part placements, imported-model fixtures, and part patterns across setups
    Given a prismatic-block 3D model
    And an auxiliary model referenced by a setup part placement, an imported-model fixture, and a part pattern
    And a 2d-contour operation with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    When I remove the auxiliary model from the project
    Then the auxiliary model is absent from the project models list
    And no setup retains part placements referencing the removed model
    And no setup retains imported-model fixtures referencing the removed model
    And no setup retains part patterns referencing the removed model
    And the contour operation is flagged out of date

  Scenario: Applying a rigid transform to a project model updates its translation and flags operations out of date
    Given a variable "shift_x" with an arbitrary value between 5 and 25
    And a variable "shift_y" with an arbitrary value between 5 and 25 that is not equal to $shift_x
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    When I translate the primary part model by $shift_x mm in X and $shift_y mm in Y
    Then the primary part model translation equals $shift_x mm in X and $shift_y mm in Y
    And the facing operation is flagged out of date

  Scenario: Updating a model role and import unit override flags operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    When I update the primary model metadata to fixture role with inch import units
    Then the primary model role equals fixture
    And the primary model import unit override equals inch
    And the facing operation is flagged out of date

  Scenario: Submitting an unchanged model metadata update leaves up-to-date operations unchanged
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    When I submit a model metadata update matching the current role and import units
    Then the primary model role equals part
    And the facing operation remains up to date

  Scenario: Reloading a compatible revised CAD model rebinds selected faces and flags affected operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter selecting a pocket face
    And baseline toolpaths have been generated for the setup
    When I reload the primary part model from a compatible revised CAD file
    Then the primary part model checksum matches the revised CAD file
    And the pocket operation retains valid face bindings
    And the pocket operation is flagged out of date

  Scenario: Reloading an incompatible revised CAD model with re-selection disallowed rejects the reload without mutating the project
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter selecting a pocket face
    And baseline toolpaths have been generated for the setup
    When I reload the primary part model from an incompatible CAD file with re-selection disallowed
    Then the model management or reload request is rejected with a reload-needs-repick-rejected error
    And the primary part model checksum remains unchanged
    And the pocket operation remains up to date

  Scenario Outline: Submitting an invalid <fault> model management or reload request leaves project models unchanged and reports a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an invalid <fault> model management or reload request
    Then the model management or reload request is rejected with a <fault> error
    And the project models list and model transforms remain unchanged

    Examples:
      | fault                       |
      | duplicate-model-id          |
      | unknown-model-id            |
      | non-finite-model-transform  |
      | out-of-range-model-index    |
      | reload-needs-repick-rejected |

  Scenario: Undoing a model removal restores the removed model, imported-model fixture, placement, and pattern references
    Given a prismatic-block 3D model
    And an auxiliary model referenced by a setup part placement, an imported-model fixture, and a part pattern
    And the auxiliary model has been removed from the project
    When I invoke Undo
    Then the auxiliary model is present in the project models list
    And the setup contains the restored imported-model fixture referencing the auxiliary model
    And the setup contains the restored part placement and part pattern referencing the auxiliary model
