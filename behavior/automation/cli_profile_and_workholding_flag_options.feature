@automation
Feature: Command-Line Profile Edit Flags, Workholding Geometry Flags, Keep-Out Clear/Unlink, and Sketch Authoring Options
  As a CNC Machinist
  I want command-line machine/post edit flags, workholding geometry flags, keep-out clear/unlink flags, and sketch face-anchor, polyline, and text creation options to persist deterministically
  So that full shop configuration and fixture authoring can be automated via CLI flags

  Scenario: Command-line machines edit updates custom machine kinematics from a file and flag overrides
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a variable "max_rpm_val" with an arbitrary integer between 16000 and 24000
    And a custom machine profile cloned in an isolated CLI config directory
    When I edit the custom machine via CLI from file with max RPM $max_rpm_val
    Then inspecting the custom machine reports max RPM $max_rpm_val and updated kinematic limits

  Scenario: Command-line posts edit updates custom post dialect flags from a file
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a variable "line_limit" with an arbitrary integer between 64 and 96
    And a custom post profile cloned in an isolated CLI config directory
    When I edit the custom post via CLI from file with expanded drill cycles and max line length $line_limit
    Then inspecting the custom post reports expanded drill cycles enabled and max line length $line_limit

  Scenario Outline: Command-line workholding commands apply specialized geometry and omission flags
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run CLI workholding command with option <option>
    Then reloading the project confirms workholding option <option> took effect

    Examples:
      | option        |
      | no-base-plate |
      | no-spoilboard |
      | jaw-thickness |
      | chuck-end     |

  Scenario: Command-line keepout edit clears bound geometry when clear-geometry flag is set
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a sample sketch, vise fixture, and shared keep-out exist in the project
    When I clear the shared keep-out geometry via CLI
    Then reloading the project shows 0 selections and 0 fixtures on the shared keep-out

  Scenario: Command-line keepout apply-to-setup unlinks a shared keep-out from operations
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And a shared keep-out region linked to the primary operation
    When I unlink the shared keep-out across the setup via CLI
    Then reloading the project shows 0 shared keep-out links on the primary operation

  Scenario Outline: Command-line sketch commands create face-anchored layers, polylines, and typography text
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I author CLI sketch option <option> on the project
    Then reloading the project confirms CLI sketch option <option> persisted

    Examples:
      | option           |
      | face-anchor      |
      | polyline         |
      | text             |
      | edit-face-anchor |

  Scenario Outline: Command-line tools edit updates specialty cutter geometry flags
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a specialty <cutter> cutter exists in the project tool library
    When I edit specialty <cutter> cutter geometry flags via CLI
    Then reloading the project confirms updated CLI geometry on the <cutter> cutter

    Examples:
      | cutter       |
      | ball         |
      | bull-nose    |
      | chamfer      |
      | tapered-ball |

  Scenario: Command-line setup set-wcs applies selected-feature origin, flip-z, clocking, and slot flags
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I configure setup WCS origin and clocking flags via CLI
    Then reloading the project confirms the CLI WCS slot, flip-z, and clocking persisted
