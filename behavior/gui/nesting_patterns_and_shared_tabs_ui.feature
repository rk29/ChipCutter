@gui @nesting
Feature: Setup Inspector Patterns, 2D Sheet Nesting, and Shared Holding Tabs UI
  As a CNC Machinist
  I want to configure rectangular arrays, polar arrays, and mirrored instances from the Setup Inspector with undo support, run 2D sheet nesting with clear sheet utilization and overflow feedback, and toggle shared holding tabs in the Contour Operation Inspector without layout drift or missing glyphs
  So that multi-up production layouts and sheet nesting can be configured visually and reliably inside the desktop workspace

  @ignore
  Scenario: Create rectangular, polar, and mirrored part instances from the Setup Inspector pattern controls and revert with undo
    Given an open desktop workspace
    And the workspace contains an imported 3D model and a setup
    When I apply a rectangular-array part pattern from the Setup Inspector
    And I apply a polar-array part pattern from the Setup Inspector
    And I apply a mirrored part pattern from the Setup Inspector
    And I invoke undo
    Then the Setup Inspector pattern controls update the placed part instances cleanly and revert with undo

  @ignore
  Scenario: Configure and run 2D sheet nesting from the Setup Inspector showing sheet utilization and overflow feedback cleanly
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models in the setup
    When I configure sheet dimensions, spacing, and grain-direction rotation in the Setup Inspector nesting controls
    And I run 2D sheet nesting from the Setup Inspector
    Then the Setup Inspector displays sheet utilization and reports any unplaced overflow parts clearly

  @ignore
  Scenario: Enable shared holding tabs in the Contour Operation Inspector and keep the pattern, nesting, and shared-tab controls layout-stable without missing glyphs
    Given an open desktop workspace
    And the workspace contains multiple imported 3D part models and a 2d-contour operation in the setup
    When I enable shared holding tabs in the Contour Operation Inspector
    And I inspect the Setup Inspector pattern and nesting controls alongside the Contour Operation Inspector shared-tab controls
    Then shared holding tabs are enabled on the contour operation
    And the pattern, nesting, and shared-tab inspector controls maintain stable layout with zero missing glyphs
