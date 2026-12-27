@setups @placement @patterns @nesting
Feature: Part Placement, Model Pose, Pattern, and Sheet Nesting Command Parity Across Surfaces
  As a CNC Machinist
  I want part pose, mirrored placement, multi-part arrange and align, part patterns, and sheet nesting edits to enforce identical mirrored bounds, atomic multi-instance patterns, sheet-nest cleanup, carryover invalidation, and Undo behavior across desktop, command-line, and automation interfaces
  So that multi-part layouts and nested sheets produce identical toolpaths and reliable Undo history across every surface

  @ignore
  Scenario: Setting a mirrored part placement computes mirrored part bounds and flags downstream carryover operations out of date
    Given a variable "shift_x" with an arbitrary value between 5.0 and 20.0
    And a variable "shift_y" with an arbitrary value between 5.0 and 20.0 that is not equal to $shift_x
    And a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I set the upstream part placement to X-mirrored with $shift_x mm X shift and $shift_y mm Y shift
    Then the upstream part placement has X mirroring enabled with $shift_x mm X shift and $shift_y mm Y shift
    And the mirrored part bounds reflect the mirrored placement
    And every operation in the upstream setup is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

  @ignore
  Scenario: Updating the setup model pose applies the requested translation and flags active and carryover operations out of date
    Given a variable "pose_x" with an arbitrary value between 4.0 and 18.0
    And a variable "pose_y" with an arbitrary value between 4.0 and 18.0 that is not equal to $pose_x
    And a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I update the upstream setup model pose translation by $pose_x mm in X and $pose_y mm in Y
    Then the upstream setup model pose translation equals $pose_x mm in X and $pose_y mm in Y
    And every operation in the upstream setup is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

  @ignore
  Scenario: Arranging multiple parts in a grid applies the requested inter-part spacing across surfaces
    Given a variable "part_gap" with an arbitrary value between 6.0 and 14.0
    And a multi-part project with 2 prismatic-block 3D models
    And a 3-axis setup with rectangular-box stock
    When I arrange the setup parts in a grid with $part_gap mm inter-part spacing
    Then the arranged parts have non-overlapping footprints separated by at least $part_gap mm

  @ignore
  Scenario: Aligning multiple parts along their minimum Y edge aligns every part edge across surfaces
    Given a multi-part project with 2 prismatic-block 3D models at staggered Y offsets
    And a 3-axis setup with rectangular-box stock
    When I align the setup parts to their shared minimum Y edge
    Then every included part shares the same minimum Y boundary coordinate

  @ignore
  Scenario: Applying a 4-quadrant XY mirror pattern creates all four mirrored instances atomically across surfaces
    Given a variable "mirror_gap" with an arbitrary value between 4.0 and 12.0
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I apply a 4-quadrant XY mirror pattern with $mirror_gap mm mirror spacing
    Then the active setup contains 4 part placement instances with mirrored orientations

  @ignore
  Scenario: Clearing all setup patterns also clears recorded sheet nesting metadata across surfaces
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And the setup parts have been nested onto a sheet
    When I clear all part patterns and sheet nesting metadata from the active setup
    Then the active setup contains 0 part patterns
    And the active setup has no recorded sheet nesting summary

  @ignore
  Scenario: Nesting parts onto a sheet with a configured spacing packs all requested copies inside the sheet boundary
    Given a variable "nest_gap" with an arbitrary value between 4.0 and 10.0
    And a variable "copy_count" with an arbitrary integer between 2 and 4
    And a prismatic-block 3D model
    And a 3-axis setup with sheet stock large enough for $copy_count nested copies
    When I nest $copy_count copies of the part onto the sheet with $nest_gap mm inter-part spacing
    Then the active setup contains $copy_count nested part placements inside the sheet boundary
    And the active setup records a sheet nesting summary

  @ignore
  Scenario Outline: Submitting an invalid <fault> part placement or nesting request leaves placements unchanged and reports a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit an invalid <fault> part placement or nesting request
    Then the part placement request is rejected with a <fault> error
    And the active setup part placements remain unchanged

    Examples:
      | fault                    |
      | non-finite-part-pose     |
      | negative-arrange-spacing |
      | unknown-pattern-id       |
      | oversized-sheet-nest-part |

  @ignore
  Scenario: Undoing a 4-quadrant XY mirror pattern removes all generated mirrored instances in a single Undo step
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 4-quadrant XY mirror pattern has been applied to the active setup
    When I invoke Undo
    Then the active setup contains 1 part placement instance
    And the active setup contains 0 part patterns
