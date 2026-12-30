@automation
Feature: Local Automation Tool Calculator, Presets, Machine Sync, and Static Catalog Resources
  As a CNC Machinist
  I want local automation to calculate coupled feeds and speeds with radial chip thinning, match or remove cutting presets, sync tools from a machine, and serve static catalog resources
  So that automated tooling workflows compute valid cutting parameters and read built-in shop catalogs deterministically

  Scenario: Local automation tool calculator computes SFM, chipload, and radial chip-thinning compensation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a variable "cutter_dia" with an arbitrary value between 6 and 12
    And a variable "sfm_target" with an arbitrary value between 140 and 240
    And a variable "chipload_target" with an arbitrary value between 0.02 and 0.05
    When I calculate feeds for $cutter_dia mm at $sfm_target m/min and $chipload_target mm/tooth via local automation
    Then local automation tool calculator reports positive RPM matching $sfm_target m/min for diameter $cutter_dia mm
    And local automation tool calculator reports active radial chip-thinning feed boost above base feed

  Scenario: Local automation matches a cutting preset for the active project material
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an unused spare cutter exists in the project tool library
    When I match a cutting preset for the primary tool through local automation
    Then local automation preset match returns a finite derived cutting preset with positive RPM and feed

  Scenario: Local automation removes an existing custom cutting preset from a project tool
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom cutting preset exists on the primary project tool
    When I remove the custom cutting preset from the primary tool through local automation
    Then the primary tool no longer contains the removed custom cutting preset

  Scenario: Local automation synchronizes tools from a built-in CNC machine definition
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I synchronize project tools from the active machine through local automation
    Then local automation tool sync reports a positive project tool count matching the machine catalog

  Scenario Outline: Local automation static catalog resource returns structured built-in definitions
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I read static catalog resource <resource> through local automation
    Then static catalog resource <resource> returns non-empty built-in definitions

    Examples:
      | resource     |
      | machines     |
      | materials    |
      | global-tools |

  Scenario Outline: Local automation edits specialty cutter geometry dimensions in the project library
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a specialty <cutter> cutter exists in the project tool library
    When I edit specialty <cutter> cutter geometry through local automation
    Then local automation confirms updated geometry persisted on the <cutter> cutter

    Examples:
      | cutter       |
      | ball         |
      | bull-nose    |
      | chamfer      |
      | lollipop     |
      | dovetail     |
      | slot-mill    |
      | thread-mill  |
      | tapered-ball |

  Scenario: Local automation duplicates a built-in cutter inside the global tool library
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I duplicate a built-in cutter in the global library through local automation
    Then local automation confirms the cloned global cutter ID and positive library count

  Scenario: Local automation synchronizes project tools from the global tool library
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I synchronize project tools from the global library through local automation
    Then local automation confirms synchronized project tool count from the global library
