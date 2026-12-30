@automation
Feature: Local Automation Operation Selections, Boundaries, Rest Sources, Setup Modes, and Workholding Updates
  As a CNC Machinist
  I want local automation to append or toggle operation face selections, assign local keep-out or machining boundaries, configure rest-machining sources, switch setup stock or rotary modes, and update fixture auto-avoid or plate clamps
  So that automated CAM setups can configure full 3D machining constraints deterministically

  Scenario Outline: Local automation updates operation face selections with append and toggle modes
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a pocket operation with one preselected planar face
    When I apply automation face selection mode <mode> on the operation
    Then local automation confirms exact selected face count for selection mode <mode>

    Examples:
      | mode   |
      | append |
      | toggle |

  Scenario Outline: Local automation configures machining and local-avoid targets on an operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I assign operation boundary target <target> through local automation
    Then local automation confirms operation boundary target <target> persisted on the operation

    Examples:
      | target      |
      | local-avoid |
      | machining   |

  Scenario Outline: Local automation configures rest-machining source modes on an operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I configure operation rest-machining source <rest_source> through local automation
    Then the operation persists rest-machining source <rest_source>

    Examples:
      | rest_source    |
      | preceding      |
      | reference-tool |

  Scenario Outline: Local automation configures relative-box stock and indexed 3+1 setup modes
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I configure setup mode <setup_mode> through local automation
    Then the setup persists configuration mode <setup_mode>

    Examples:
      | setup_mode        |
      | relative-box      |
      | indexed-3plus1    |
      | fixed-box         |
      | relative-cylinder |

  Scenario: Local automation enables automatic fixture avoidance on a setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And automatic fixture avoidance is disabled on the setup
    When I enable setup auto-avoid fixtures through local automation
    Then local automation confirms setup auto-avoid fixtures is enabled

  Scenario: Local automation updates a modular fixture plate clamp position and bolt size
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a modular fixture plate with a bolt-down clamp exists on the setup
    When I update the modular fixture plate clamp through local automation
    Then local automation confirms the updated fixture plate clamp grid position and bolt diameter

  Scenario: Local automation configures contour holding tabs on a 2D contour operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2D contour operation exists on the setup
    When I configure holding tabs on the contour operation via local automation
    Then local automation confirms holding tabs persisted on the contour operation

  Scenario: Local automation selects part outer silhouettes on a 2D contour operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2D contour operation exists on the setup
    When I select part outer silhouettes on the contour operation via local automation
    Then local automation confirms outer-silhouette selection persisted on the contour operation

  Scenario Outline: Local automation updates geometry overrides across workholding fixture types
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an automation <fixture_kind> fixture exists on the setup
    When I update the <fixture_kind> fixture dimensions through local automation
    Then local automation confirms updated dimensions on the <fixture_kind> fixture

    Examples:
      | fixture_kind     |
      | clamp            |
      | spoilboard       |
      | box-keepout      |
      | cylinder-keepout |
      | fixture-plate    |
      | rotary-module    |
