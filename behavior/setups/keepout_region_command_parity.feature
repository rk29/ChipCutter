@setups @workholding @keepout
Feature: Keep-Out Region Command Parity Across Surfaces
  As a CNC Machinist
  I want creating, editing, suppressing, linking, setup-wide applying, promoting, detaching, and removing shared keep-out regions to enforce identical clearance validation, scoped rest machining invalidation, and Undo behavior across desktop, command-line, and automation interfaces
  So that workholding exclusion zones stay synchronized and never leave stale rest-machining passes or needlessly invalidate unrelated setups

  @ignore
  Scenario: Creating a shared keep-out region with distinct radial and axial clearances registers both clearances across surfaces
    Given a variable "radial_clearance" with an arbitrary value between 1.5 and 5.0
    And a variable "axial_clearance" with an arbitrary value between 1.5 and 5.0 that is not equal to $radial_clearance
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a sketched keep-out boundary on the part
    When I create a shared keep-out region with $radial_clearance mm radial clearance and $axial_clearance mm axial clearance
    Then the project contains 1 shared keep-out region
    And the shared keep-out region has $radial_clearance mm radial clearance
    And the shared keep-out region has $axial_clearance mm axial clearance

  @ignore
  Scenario Outline: Applying a <keepout_change> change to a linked shared keep-out flags linked and downstream rest operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And a shared keep-out region linked to the roughing operation
    And an independent second 3-axis setup with a facing operation
    And baseline toolpaths have been generated for all setups
    When I apply the <keepout_change> shared keep-out action
    Then the linked roughing operation is flagged out of date
    And the downstream rest machining operation is flagged out of date
    And the operation in the unrelated setup remains up to date

    Examples:
      | keepout_change        |
      | clearance-update      |
      | suppression-toggle    |
      | unlink-from-operation |
      | remove-shared-region  |

  @ignore
  Scenario: Applying a shared keep-out region to all operations in a setup links every operation in that setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a 2d-contour operation with a flat-endmill cutter
    And an unlinked shared keep-out region in the project
    When I apply the shared keep-out region to all operations in the active setup
    Then every operation in the active setup links the shared keep-out region
    And every operation in the active setup is flagged out of date

  @ignore
  Scenario: Promoting a local operation keep-out creates a linked shared keep-out region
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation with a flat-endmill cutter
    And a local keep-out region configured on the contour operation
    When I promote the contour operation local keep-out to a shared keep-out region
    Then the project contains 1 shared keep-out region
    And the contour operation links the promoted shared keep-out region
    And the contour operation has no remaining local keep-out geometry

  @ignore
  Scenario: Detaching a linked shared keep-out copies its exclusion geometry into the operation local keep-out
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation with a flat-endmill cutter
    And a shared keep-out region linked to the contour operation
    When I detach the shared keep-out region into a local keep-out on the contour operation
    Then the project contains 1 shared keep-out region
    And the contour operation no longer links the shared keep-out region
    And the contour operation holds the copied local keep-out geometry

  @ignore
  Scenario Outline: Submitting an invalid <fault> shared keep-out request leaves project keep-out regions unchanged and reports a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a shared keep-out region in the project
    When I submit an invalid <fault> shared keep-out request
    Then the shared keep-out request is rejected with a <fault> error
    And the project shared keep-out list remains unchanged

    Examples:
      | fault                       |
      | duplicate-keepout-id        |
      | unknown-keepout-id          |
      | negative-keepout-clearance  |

  @ignore
  Scenario: Undoing removal of a shared keep-out region restores the region and its operation link
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a shared keep-out region linked to the facing operation
    And the shared keep-out region has been removed from the project
    When I invoke Undo
    Then the project contains 1 shared keep-out region
    And the facing operation links the restored shared keep-out region
