@gui @inspector
Feature: Pocket and 3D Waterline Operation Inspector Parity
  As a CNC Machinist
  I want the operation inspector to show only depth-pass and finish-wall lead controls that each clearing strategy actively honors
  So that every visible stepdown, lead-in, lead-out, and seam-overlap control maps directly to real toolpath behavior

  @gui
  Scenario: 3D Waterline Passes tab always exposes stepdown controls without a hiding multiple-depths toggle
    Given an open desktop workspace
    And the workspace has a 3D Waterline operation and a 2D Pocket operation
    When I inspect the 3D Waterline Passes tab across adaptive and non-adaptive modes
    Then the 3D Waterline Passes tab always shows Maximum Stepdown, shows Even Stepdowns only when non-adaptive, and never hides them behind a Multiple Depths toggle

  @gui
  Scenario: 2D Pocket Linking tab exposes finish-wall lead controls only when wall finishing is enabled
    Given an open desktop workspace
    And the workspace has a 3D Waterline operation and a 2D Pocket operation
    When I inspect the 2D Pocket Linking tab with wall finishing enabled and disabled
    Then the 2D Pocket Linking tab shows Finish Wall Lead-In, Lead-Out, and Seam controls only when wall finishing is enabled
