@gui @nesting
Feature: Setup Inspector Patterns, 2D Sheet Nesting, and Shared Holding Tabs UI
  As a CNC Machinist
  I want to configure rectangular arrays, polar arrays, and mirrored instances from the Setup Inspector with undo support, run 2D sheet nesting with concrete sheet utilization and overflow feedback, and toggle shared holding tabs in the Contour Operation Inspector without layout drift or missing glyphs
  So that multi-up production layouts and sheet nesting can be configured visually and verified with the Measure tool inside the desktop workspace

  Scenario: Rectangular 3 by 2 array pattern spaces part instances by randomized X and Y pitch verified with the Measure tool
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And a variable "dx" with an arbitrary value between 55 and 95
    And a variable "dy" with an arbitrary value between 45 and 85 that is not equal to $dx
    When I apply a 3 by 2 rectangular-array pattern with X spacing $dx mm and Y spacing $dy mm in the Setup Inspector
    Then the active setup contains 6 placed instances
    And the Measure tool reports $dx mm horizontal and 0 mm vertical spacing along rows
    And the Measure tool reports $dy mm vertical spacing between rows

  Scenario: 6-instance rotating polar array pattern places instances at randomized orbit radius verified with the Measure tool
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And a variable "radius" with an arbitrary value between 35 and 60
    When I apply a 6-instance rotating polar-array pattern with orbit radius $radius mm in the Setup Inspector
    Then the active setup contains 6 placed instances
    And the Measure tool reports radial distance $radius mm from pattern center to all 6 instances spaced 60 degrees apart with matching rotation

  Scenario: X-axis mirrored pattern places a mirrored twin equidistant from randomized mirror plane verified with the Measure tool
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And a variable "offset" with an arbitrary value between 75 and 115
    When I apply an X-axis mirrored pattern at line offset $offset mm in the Setup Inspector
    Then the active setup contains 2 placed instances
    And the Measure tool reports the mirrored twin flagged mirrored across X
    And the mirrored twin is equidistant from X equals $offset mm with matching Y and Z

  Scenario: Undoing an applied rectangular-array pattern restores the single pre-pattern part instance
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    And a variable "dx" with an arbitrary value between 55 and 95
    And a variable "dy" with an arbitrary value between 45 and 85 that is not equal to $dx
    And a 3 by 2 rectangular-array pattern with X spacing $dx mm and Y spacing $dy mm has been applied in the Setup Inspector
    When I invoke undo
    Then the active setup contains 1 placed instance at the original pre-pattern position and orientation

  Scenario: Configure and run 2D sheet nesting from the Setup Inspector showing concrete sheet utilization and overflow count
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I configure sheet dimensions, spacing, and grain-direction rotation in the Setup Inspector nesting controls
    And I run 2D sheet nesting from the Setup Inspector
    Then the Setup Inspector reports utilization in 0 to 100 percent, placed parts within sheet bounds, and exact unplaced overflow count

  Scenario: Enabling shared holding tabs in the Contour Operation Inspector sets the flag with layout drift within 1 px
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models and a 2d-contour operation in the setup
    When I enable shared holding tabs in the Contour Operation Inspector
    Then shared holding tabs are enabled on the contour operation
    And the Contour Operation Inspector shared-tab controls maintain layout drift within 1 px and zero exotic glyphs

  Scenario: Setup Inspector pattern and 2D sheet nesting controls maintain layout drift within 1 px and zero exotic glyphs
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models and a 2d-contour operation in the setup
    When I inspect the Setup Inspector pattern and nesting controls
    Then the Setup Inspector pattern and nesting controls maintain layout drift within 1 px
    And the Setup Inspector pattern and nesting controls render with zero exotic glyphs
