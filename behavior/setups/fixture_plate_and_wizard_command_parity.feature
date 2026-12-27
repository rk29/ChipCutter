@setups @workholding @fixture-plate @wizards
Feature: Fixture Plate Hardware and Workholding Wizard Command Parity Across Surfaces
  As a CNC Machinist
  I want adding, editing, and removing fixture plate pins and hold-down clamps as well as running workholding wizards to enforce identical parameter fidelity, slot validation, work-origin cleanup, unique identifier allocation, automatic cutter assignment, and Undo behavior across desktop, command-line, and automation interfaces
  So that modular fixture plates and wizard-generated setups stay accurate and collision-safe across every workflow

  @ignore
  Scenario: Adding a plate hold-down clamp preserves distinct bolt diameter and strap height across surfaces
    Given a variable "bolt_diameter" with an arbitrary value between 4.0 and 8.0
    And a variable "strap_height" with an arbitrary value between 10.0 and 18.0
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a metric modular fixture plate in the active setup
    When I add a fixture plate clamp with $bolt_diameter mm bolt diameter and $strap_height mm strap height
    Then the fixture plate contains 1 hold-down clamp
    And the hold-down clamp bolt diameter equals $bolt_diameter mm
    And the hold-down clamp strap height equals $strap_height mm

  @ignore
  Scenario: Updating a fixture plate locating pin position flags active and carryover setup operations out of date
    Given a variable "pin_col" with an arbitrary integer between 2 and 5
    And a variable "pin_row" with an arbitrary integer between 2 and 5 that is not equal to $pin_col
    And a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a metric modular fixture plate with a locating pin
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I move the fixture plate locating pin to grid column $pin_col and row $pin_row
    Then the locating pin sits at grid column $pin_col and row $pin_row
    And every operation in the upstream setup is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

  @ignore
  Scenario: Removing a fixture plate locating pin clears any work origin referencing that pin and flags carryover operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a metric modular fixture plate with a locating pin set as the setup work origin
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I remove the locating pin from the modular fixture plate
    Then the fixture plate contains 0 locating pins
    And the upstream setup work origin reverts from the removed locating pin to stock box origin
    And every operation in the upstream setup is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

  @ignore
  Scenario Outline: Running the <wizard_kind> workholding wizard allocates unique identifiers and assigns compatible tools across surfaces
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run the <wizard_kind> workholding wizard on the active setup
    Then every setup and sketch in the project has a unique identifier
    And every wizard-generated operation has an assigned compatible cutter

    Examples:
      | wizard_kind            |
      | two-sided-flip-jig     |
      | soft-jaws              |
      | fixture-plate-workflow |

  @ignore
  Scenario: Running the two-sided flip jig wizard a second time generates distinct setup and sketch identifiers without collisions
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And the two-sided flip jig wizard has already been applied once
    When I run the two-sided-flip-jig workholding wizard on the active setup
    Then every setup and sketch in the project has a unique identifier
    And the project contains at least 3 setups

  @ignore
  Scenario Outline: Submitting an invalid <fault> fixture plate hardware request leaves plate hardware unchanged and reports a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a metric modular fixture plate with 1 locating pin and 1 hold-down clamp
    When I submit an invalid <fault> fixture plate hardware request
    Then the fixture plate hardware request is rejected with a <fault> error
    And the fixture plate hardware list remains unchanged

    Examples:
      | fault                   |
      | out-of-bounds-plate-slot |
      | wrong-plate-hole-kind   |
      | duplicate-hardware-id   |
      | unknown-hardware-id     |

  @ignore
  Scenario: Undoing removal of a fixture plate locating pin restores both the pin and the locating-pin work origin
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a metric modular fixture plate with a locating pin set as the setup work origin
    And the locating pin has been removed from the modular fixture plate
    When I invoke Undo
    Then the fixture plate contains 1 locating pin
    And the active setup work origin references the restored locating pin
