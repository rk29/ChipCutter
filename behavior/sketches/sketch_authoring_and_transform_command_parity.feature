@sketches @vectors @typography
Feature: 2D Sketch Authoring, Typography, Vector Import, and Layer Transform Command Parity
  As a CNC Machinist
  I want adding, editing, moving, reordering, transforming, rebinding, and rebuilding 2D sketches and vector layers to enforce identical collision-free identifiers, custom font region evaluation, normalized circle coordinates, dependent rest and carryover invalidation, and Undo behavior across desktop, command-line, and automation interfaces
  So that 2D sketches, lettering, and imported drawings stay accurate and synchronized across surfaces without losing custom fonts or leaving stale toolpaths

  @ignore
  Scenario: Adding a new sketch after deleting an earlier sketch assigns a collision-free sketch identifier
    Given a pure-2D project with two parametric sketches
    And the first sketch layer has been removed from the project
    When I add a new empty sketch layer to the active setup
    Then the project contains 2 sketch layers with distinct identifiers

  @ignore
  Scenario: Importing a 2D vector drawing with an initial scale transform creates a scaled sketch layer with closed machinable regions
    Given a variable "scale_factor" with an arbitrary value between 1.25 and 2.0
    And a pure-2D project with an existing sketch layer
    When I import a 2D vector drawing into a new sketch layer scaled by $scale_factor
    Then the project contains 2 sketch layers with distinct identifiers
    And the imported sketch layer reports at least 1 closed machinable region scaled by $scale_factor

  @ignore
  Scenario: Adding custom font outline text to a sketch builds closed lettering regions and flags dependent operations out of date
    Given a variable "cap_height" with an arbitrary value between 10.0 and 22.0
    And a pure-2D project with a sketch layer and a custom font loaded
    And a 2d-pocket operation referencing the sketch layer
    And baseline toolpaths have been generated for the setup
    When I add custom font outline text of cap height $cap_height mm to the sketch layer
    Then the sketch layer reports closed lettering regions built from the custom font
    And the pocket operation is flagged out of date

  @ignore
  Scenario: Moving a sketch circle shifts its center by the requested offsets and flags dependent, rest machining, and carryover operations out of date
    Given a variable "shift_x" with an arbitrary value between 4.0 and 12.0
    And a variable "shift_y" with an arbitrary value between 4.0 and 12.0 that is not equal to $shift_x
    And a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a 2D sketch containing a circle entity
    And a 2d-pocket operation with a larger-flat-endmill cutter referencing the sketch
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I move the sketch circle by $shift_x mm in X and $shift_y mm in Y
    Then the sketch circle center shifts by $shift_x mm in X and $shift_y mm in Y
    And the roughing pocket operation is flagged out of date
    And the downstream rest machining operation is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

  @ignore
  Scenario: Rebinding a face-anchored sketch to another planar CAD face flags dependent operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2D sketch anchored to the top planar face of the part
    And a 2d-contour operation referencing the face-anchored sketch
    And baseline toolpaths have been generated for the setup
    When I rebind the sketch layer anchor to an alternate planar face on the part
    Then the sketch layer reports the updated planar face anchor
    And the contour operation is flagged out of date

  @ignore
  Scenario: Toggling sketch visibility updates layer visibility without flagging clean dependent operations out of date
    Given a pure-2D project with a visible sketch layer
    And a 2d-contour operation referencing the sketch layer
    And baseline toolpaths have been generated for the setup
    When I hide the sketch layer
    Then the sketch layer is marked hidden
    And the contour operation remains up to date

  @ignore
  Scenario: Applying a 2D layer transform scales and translates every sketch entity atomically and flags dependent operations out of date
    Given a variable "scale_factor" with an arbitrary value between 1.25 and 1.75
    And a variable "shift_x" with an arbitrary value between 5.0 and 15.0
    And a pure-2D project with a sketch containing two circles
    And a 2d-contour operation referencing the sketch layer
    And baseline toolpaths have been generated for the setup
    When I apply a 2D sketch layer transform scaling by $scale_factor and translating by $shift_x mm in X
    Then the sketch entity spacing scales by $scale_factor
    And the sketch centroid shifts by $shift_x mm in X
    And the contour operation is flagged out of date

  @ignore
  Scenario: Rebuilding sketches refreshes evaluated sketch regions and flags dependent operations out of date
    Given a pure-2D project with a parametric sketch layer
    And a 2d-contour operation referencing the sketch layer
    And baseline toolpaths have been generated for the setup
    When I rebuild all sketch layers in the project
    Then the parametric sketch reports evaluated closed regions
    And the contour operation is flagged out of date

  @ignore
  Scenario Outline: Submitting an invalid <fault> sketch authoring request leaves sketch layers unchanged and reports a specific error
    Given a pure-2D project with a sketch containing a named circle entity
    When I submit an invalid <fault> sketch authoring request
    Then the sketch authoring request is rejected with a <fault> error
    And the project sketch layers remain unchanged

    Examples:
      | fault                     |
      | blank-sketch-name         |
      | duplicate-entity-id       |
      | non-finite-move-offset    |
      | zero-layer-scale-factor   |
      | out-of-range-sketch-index |

  @ignore
  Scenario: Undoing a sketch visibility toggle restores the previous sketch visibility state
    Given a pure-2D project with a visible sketch layer
    And the sketch layer has been hidden
    When I invoke Undo
    Then the sketch layer is marked visible
