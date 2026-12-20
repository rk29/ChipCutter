@automation
Feature: Command-Line Human-Readable Terminal Output, Error Exits, and Custom Fixture Management
  As a CNC Machinist
  I want command-line inspection, catalog, generation, simulation, advisor, backplot, and posting commands to render readable terminal output, invalid files or identifiers to exit with non-zero errors, and custom fixture attachment and removal to persist
  So that running ChipCutter interactively from the terminal is predictable and script-safe

  Scenario Outline: Command-line inspection subcommand renders human-readable terminal output
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    And a 3-axis setup with exact-model-box stock
    And a facing operation with a flat-endmill cutter
    When I run the command-line <command> command in human-readable format
    Then the human-readable <command> terminal output reports the expected project summary fields

    Examples:
      | command       |
      | inspect       |
      | setup-inspect |
      | op-inspect    |
      | measure       |
      | validate      |

  Scenario Outline: Command-line catalog subcommand renders a human-readable terminal table
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run the command-line <catalog> command in human-readable format
    Then the human-readable <catalog> terminal output lists known built-in shop entries

    Examples:
      | catalog        |
      | tools-list     |
      | machines-list  |
      | posts-list     |
      | materials-list |
      | samples-list   |

  Scenario: Command-line generate renders a human-readable toolpath generation summary
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run the command-line generate command in human-readable format
    Then the human-readable generate terminal output reports the expected execution summary

  Scenario: Command-line sim renders a human-readable stock simulation summary
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run the command-line sim command in human-readable format
    Then the human-readable sim terminal output reports the expected execution summary

  Scenario: Command-line advisor renders a human-readable machinability advisor summary
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run the command-line advisor command in human-readable format
    Then the human-readable advisor terminal output reports the expected execution summary

  Scenario: Command-line verify-gcode renders a human-readable backplot verification summary
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And an external G-code file containing a valid multi-pass cutting program
    When I run the command-line verify-gcode command in human-readable format
    Then the human-readable verify-gcode terminal output reports the expected execution summary

  Scenario: Command-line post renders a human-readable G-code posting summary
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    When I run the command-line post command in human-readable format
    Then the human-readable post terminal output reports the expected execution summary

  Scenario Outline: Command-line exits non-zero and names the missing resource for invalid invocations
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run the command-line tool with <error_case>
    Then the command-line invocation for <error_case> exits non-zero and names the missing resource in stderr

    Examples:
      | error_case           |
      | missing-project-file |
      | unknown-setup-id     |
      | unknown-operation-id |
      | unknown-tool-id      |
      | unknown-machine-id   |
      | unknown-post-id      |

  Scenario: Adding a custom fixture model through the command-line persists the fixture entry on the setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom fixture mesh file saved on disk
    When I add the custom fixture model to the setup through the command-line
    Then reloading the setup lists the added custom fixture ID in human-readable output

  Scenario: Removing an existing workholding fixture through the command-line leaves zero fixtures on the setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom fixture mesh file saved on disk
    And the custom fixture model has been added to the setup through the command-line
    When I remove the workholding fixture from the setup through the command-line
    Then reloading the setup leaves 0 workholding fixtures
