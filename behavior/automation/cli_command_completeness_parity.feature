@automation
Feature: Command-Line Command Completeness Parity Across Workholding, Operations, Keep-Outs, Sketches, and Models
  As a CNC Machinist
  I want every workholding, operation tab and preset materialization, keep-out promotion and reordering, sketch management, and model metadata command available on the command-line
  So that full CAM project authoring and editing scripts operate end to end without desktop-only gaps

  Scenario Outline: Command-line workholding <action> persists updated fixture configuration
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And command-line workholding precondition state for <action>
    When I execute command-line workholding completeness action <action>
    Then the reloaded project persists the command-line workholding <action> outcome

    Examples:
      | action                |
      | edit-fixture          |
      | duplicate-fixture     |
      | reorder-fixture       |
      | set-auto-avoid        |
      | remove-plate-hardware |
      | edit-plate-pin        |
      | edit-plate-clamp      |

  Scenario: Command-line op set-tabs attaches holding tabs to a contour operation
    Given a variable "tab_spacing" with an arbitrary value between 15.0 and 40.0
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation with a flat-endmill cutter
    When I configure contour holding tabs of spacing $tab_spacing mm via the command-line
    Then the reloaded contour operation persists holding tabs of spacing $tab_spacing mm

  Scenario: Command-line op materialize-preset saves a derived cutting preset onto the project tool
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    When I materialize the derived cutting preset for the operation via the command-line
    Then the reloaded project tool contains the materialized cutting preset

  Scenario Outline: Command-line keepout <action> updates setup and shared keep-out regions
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And command-line keepout precondition state for <action>
    When I execute command-line keepout completeness action <action>
    Then the reloaded project persists the command-line keepout <action> outcome

    Examples:
      | action            |
      | promote-to-shared |
      | detach-to-local   |
      | reorder-shared    |

  Scenario Outline: Command-line sketch <action> updates project sketches and entities
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And command-line sketch precondition state for <action>
    When I execute command-line sketch completeness action <action>
    Then the reloaded project persists the command-line sketch <action> outcome

    Examples:
      | action           |
      | remove-sketch    |
      | duplicate-sketch |
      | reorder-sketch   |
      | edit-sketch      |
      | duplicate-entity |

  Scenario: Command-line project edit-model updates a model entry unit override
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I edit the project model entry unit override via the command-line
    Then the reloaded project model entry persists the updated unit override

  Scenario Outline: Command-line <fault> rejects invalid completeness arguments
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-contour operation with a flat-endmill cutter
    When I submit invalid command-line completeness request <fault>
    Then the command-line completeness request exits non-zero with diagnostic text for <fault>

    Examples:
      | fault                       |
      | unknown-fixture-edit        |
      | out-of-range-sketch-reorder |
      | non-positive-tab-width      |
      | unknown-model-edit          |
