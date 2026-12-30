@automation
Feature: Command-Line Tool Presets, Operation Controls, Topology Expansion Modes, and Specialty Cutter Flags
  As a CNC Machinist
  I want command-line subcommands to add or delete cutting presets in project and global libraries, reject invalid preset inputs, toggle operation suppression, configure operation edit flags, expand B-Rep topology previews, and create specialty cutters
  So that automated CLI job scripts can configure every tooling and operation option deterministically

  Scenario Outline: Command-line tools preset add persists a cutting preset in project and global libraries
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom tool exists in the <scope> tool library for CLI preset commands
    When I add a cutting preset in the <scope> tool library via CLI
    Then the <scope> tool library contains the newly added cutting preset

    Examples:
      | scope   |
      | project |
      | global  |

  Scenario Outline: Command-line tools preset delete removes an existing cutting preset from project and global libraries
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom tool with a removable cutting preset exists in the <scope> tool library
    When I delete the removable cutting preset from the <scope> tool library via CLI
    Then the <scope> tool library no longer contains the deleted cutting preset

    Examples:
      | scope   |
      | project |
      | global  |

  Scenario Outline: Command-line tools preset commands reject invalid preset inputs
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom tool exists in the project tool library for CLI preset commands
    When I run CLI tools preset command with fault <fault>
    Then the CLI tools preset command exits non-zero reporting fault <fault>

    Examples:
      | fault                |
      | missing-material     |
      | invalid-feed-or-speed |
      | unknown-preset-id    |

  Scenario: Command-line op suppress marks an active operation as suppressed
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I suppress the operation via CLI
    Then reloading the project shows the operation is suppressed

  Scenario: Command-line op unsuppress restores a suppressed operation to active state
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And the primary operation is marked suppressed in the project
    When I unsuppress the operation via CLI
    Then reloading the project shows the operation is unsuppressed

  Scenario Outline: Command-line op edit applies rest-source, machining-boundary, and feedrate-optimization flags
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I edit the operation via CLI using flag group <flag_group>
    Then reloading the project confirms operation flag group <flag_group> persisted

    Examples:
      | flag_group         |
      | rest-source        |
      | machining-boundary |
      | feed-optimization  |

  Scenario Outline: Command-line inspect expands B-Rep topology using each supported expansion mode
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I run CLI inspect with topology expansion mode <mode>
    Then CLI inspect reports topology expansion results for mode <mode>

    Examples:
      | mode          |
      | coplanar      |
      | tangent-chain |
      | coaxial-holes |
      | pocket-walls  |
      | all           |

  Scenario Outline: Command-line tools add creates every specialty cutter geometry class
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add a specialty <cutter> cutter to the project via CLI
    Then reloading the project contains the specialty <cutter> cutter with positive diameter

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
