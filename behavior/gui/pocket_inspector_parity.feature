@gui @inspector
Feature: Pocket and 3D Waterline Operation Inspector Parity
  As a CNC Machinist
  I want the operation inspector to show only depth-pass and finish-wall lead controls that each clearing strategy actively honors
  So that every visible stepdown, lead-in, lead-out, and seam-overlap control maps directly to real toolpath behavior

  @gui
  Scenario Outline: 3D Waterline Passes tab exposes stepdown controls for <mode> mode without a Multiple Depths toggle
    Given an open desktop workspace
    And the workspace has a 3D Waterline operation in <mode> stepdown mode
    When I inspect the 3D Waterline Passes tab
    Then the 3D Waterline Passes tab shows Maximum Stepdown without a Multiple Depths toggle
    And the 3D Waterline Passes tab stepdown controls match <mode> mode

    Examples:
      | mode     |
      | adaptive |
      | fixed    |

  @gui
  Scenario Outline: 2D Pocket Linking tab finish-wall lead controls match wall finishing <state>
    Given an open desktop workspace
    And the workspace has a 2D Pocket operation with wall finishing <state>
    When I inspect the 2D Pocket Linking tab
    Then the 2D Pocket Linking tab renders baseline retract and entry controls
    And the 2D Pocket Linking tab finish-wall lead controls match wall finishing <state>

    Examples:
      | state    |
      | enabled  |
      | disabled |
