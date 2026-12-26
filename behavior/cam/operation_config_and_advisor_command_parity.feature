@cam @advisor @tabs @rest
Feature: Operation Configuration, Selections, Holding Tabs, and Advisor Command Parity
  As a CNC Machinist
  I want operation parameter edits, cutter assignments, geometry selection changes, manual holding tab placement, derived preset materialization, and safe machinability advisor fixes to enforce identical validation, rest machining invalidation, suppressed-operation protection, and Undo behavior across desktop, command-line, and automation interfaces
  So that machining edits stay synchronized across surfaces and never wipe unrelated out-of-date operations or leave stale rest-machining passes

  @ignore
  Scenario: Editing a roughing operation parameter flags downstream rest operations out of date and preserves unrelated out-of-date operations
    Given a variable "stepdown" with an arbitrary value between 1.0 and 3.0
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And baseline toolpaths have been generated for the setup
    And the facing operation stepover has been modified without regenerating toolpaths
    When I update the roughing pocket maximum stepdown to $stepdown mm
    Then the roughing pocket maximum stepdown equals $stepdown mm
    And the roughing pocket operation is flagged out of date
    And the downstream rest machining operation is flagged out of date
    And the unrelated facing operation remains out of date

  @ignore
  Scenario: Assigning a compatible cutter embeds the cutter, matches the workpiece material preset, and flags downstream rest operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And baseline toolpaths have been generated for the setup
    When I assign a compatible alternate flat-endmill cutter from the global library to the roughing pocket operation
    Then the roughing pocket operation uses the assigned cutter embedded in the project
    And the roughing pocket operation cutting preset matches the project workpiece material
    And the roughing pocket operation is flagged out of date
    And the downstream rest machining operation is flagged out of date

  @ignore
  Scenario: Replacing an operation machining selection flags the operation and downstream rest operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And baseline toolpaths have been generated for the setup
    When I replace the roughing pocket machining selection with an alternate pocket boundary
    Then the roughing pocket operation holds the updated machining selection
    And the roughing pocket operation is flagged out of date
    And the downstream rest machining operation is flagged out of date

  @ignore
  Scenario: Placing a manual holding tab on an outer contour flags the contour operation out of date
    Given a variable "tab_position" with an arbitrary value between 0.15 and 0.85
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    When I place a manual holding tab along the outer contour at normalized position $tab_position
    Then the contour operation contains 1 manual holding tab at normalized position $tab_position
    And the contour operation is flagged out of date

  @ignore
  Scenario: Applying safe machinability advisor fixes updates active operations, flags downstream rest operations out of date, and skips suppressed operations
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an active 2d-pocket operation with an aggressive cut triggering a machinability advisor warning
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And a suppressed 2d-contour operation with an aggressive cut triggering a machinability advisor warning
    And baseline toolpaths have been generated for the setup
    When I apply safe machinability advisor fixes to the project
    Then the active roughing operation receives the safe machinability fix
    And the active roughing operation is flagged out of date
    And the downstream rest machining operation is flagged out of date
    And the suppressed contour operation cutting parameters remain unchanged

  @ignore
  Scenario: Saving an auto-derived material preset materializes a concrete preset on the embedded cutter and clears feed overrides
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation assigned a cutter using an auto-derived material preset with feed overrides
    And baseline toolpaths have been generated for the setup
    When I save the auto-derived material preset onto the operation cutter
    Then the operation embedded cutter stores a concrete preset for the project workpiece material
    And the operation selects the saved concrete material preset
    And the operation feed overrides are cleared
    And the operation is flagged out of date

  @ignore
  Scenario Outline: Submitting an invalid <fault> operation configuration request leaves the operation unchanged and reports a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    When I submit an invalid <fault> operation configuration request
    Then the operation configuration request is rejected with a <fault> error
    And the active operation configuration remains unchanged

    Examples:
      | fault                        |
      | incompatible-cutter-kind     |
      | duplicate-operation-id       |
      | out-of-range-operation-index |
      | non-finite-feedrate-override |
      | blank-operation-name         |

  @ignore
  Scenario: Undoing an operation stepdown update restores the previous maximum stepdown
    Given a variable "initial_stepdown" with an arbitrary value between 1.0 and 2.5
    And a variable "updated_stepdown" with an arbitrary value between 3.0 and 5.0
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter having $initial_stepdown mm maximum stepdown
    And the operation maximum stepdown has been updated to $updated_stepdown mm
    When I invoke Undo
    Then the operation maximum stepdown equals $initial_stepdown mm
