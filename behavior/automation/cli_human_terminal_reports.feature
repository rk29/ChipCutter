@automation
Feature: Command-Line Human-Readable Terminal Reports Across Project, Profile, Tool, Setup, Sketch, Operation, and Measure Commands
  As a CNC Machinist
  I want every major command-line subcommand to render structured human-readable terminal reports without JSON mode
  So that running ChipCutter interactively from a shell displays clear shop-floor metrics and units

  Scenario Outline: Command-line project and model commands emit human-readable terminal reports
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run human-readable project report command <command>
    Then the project report output for <command> exits zero with non-JSON summary fields

    Examples:
      | command              |
      | project-info         |
      | model-list           |
      | model-reload         |
      | bundle-pack          |
      | bundle-unpack        |
      | model-transform      |
      | setup-pose-transform |

  Scenario Outline: Command-line machine and post profile commands emit human-readable terminal reports
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run human-readable profile report command <command>
    Then the profile report output for <command> exits zero with non-JSON profile fields

    Examples:
      | command          |
      | machines-list    |
      | machines-inspect |
      | posts-list       |
      | posts-inspect    |

  Scenario Outline: Command-line tool library commands emit human-readable terminal reports
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an unused spare cutter exists in the project tool library
    When I run human-readable tool report command <command>
    Then the tool report output for <command> exits zero with non-JSON tooling fields

    Examples:
      | command       |
      | tools-list    |
      | tools-inspect |
      | tools-calc    |
      | tools-match   |
      | tools-add     |
      | tools-remove  |

  Scenario Outline: Command-line setup, workholding, keep-out, and sketch commands emit human-readable terminal reports
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a sample sketch, vise fixture, and shared keep-out exist in the project
    When I run human-readable setup or sketch report command <command>
    Then the setup or sketch report output for <command> exits zero with non-JSON fields

    Examples:
      | command          |
      | setup-list       |
      | workholding-list |
      | keepout-list     |
      | sketch-list      |
      | sketch-inspect   |
      | sketch-extract   |

  Scenario Outline: Command-line operation, reach, advisor, and build commands emit human-readable terminal reports
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run human-readable operation or CAM report command <command>
    Then the operation or CAM report output for <command> exits zero with non-JSON CAM fields

    Examples:
      | command              |
      | op-list              |
      | op-inspect-toolpath  |
      | reach                |
      | advisor-check        |
      | build                |
      | measure-clearances   |
      | measure-stock-caliper |
      | measure-sketch-pair  |

  Scenario Outline: Command-line measure renders human-readable bore measurements in metric and imperial units
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I run human-readable measure in <unit> display units
    Then the human-readable measure report exits zero and displays values in <unit> units

    Examples:
      | unit |
      | mm   |
      | in   |
