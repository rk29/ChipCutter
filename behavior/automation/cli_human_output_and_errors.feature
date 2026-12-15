@automation
Feature: Command-Line Human-Readable Terminal Output, Error Exits, and Custom Fixture Management
  As a CNC Machinist
  I want command-line inspection, catalog, generation, simulation, advisor, backplot, and posting commands to render readable terminal output, invalid files or identifiers to exit with clear non-zero errors, and custom fixture attachment and removal to persist cleanly
  So that running ChipCutter interactively from the terminal is clear, predictable, and script-safe

  @ignore
  Scenario: Command-line project, setup, operation, measurement, and validation commands render human-readable terminal summaries
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    And a 3-axis setup with exact-model-box stock
    And a facing operation with a flat-endmill cutter
    When I run the command-line inspect command in human-readable format
    And I run the command-line setup-inspect command in human-readable format
    And I run the command-line op-inspect command in human-readable format
    And I run the command-line measure command in human-readable format
    And I run the command-line validate command in human-readable format
    Then each human-readable command-line inspection output displays clear non-empty terminal summaries matching the project

  @ignore
  Scenario: Command-line tool, machine, post-processor, material, and sample catalog commands render human-readable terminal tables
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run the command-line tools-list command in human-readable format
    And I run the command-line machines-list command in human-readable format
    And I run the command-line posts-list command in human-readable format
    And I run the command-line materials-list command in human-readable format
    And I run the command-line samples-list command in human-readable format
    Then each human-readable command-line catalog output displays formatted terminal tables listing available shop entries

  @ignore
  Scenario: Command-line generation, simulation, advisor, backplot, and posting commands render human-readable terminal summaries
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And an external G-code file containing a valid multi-pass cutting program
    When I run the command-line generate command in human-readable format
    And I run the command-line sim command in human-readable format
    And I run the command-line advisor command in human-readable format
    And I run the command-line verify-gcode command in human-readable format
    And I run the command-line post command in human-readable format
    Then each human-readable command-line execution output displays clear summaries of toolpaths, simulation, advisor findings, backplot status, and posted G-code

  @ignore
  Scenario: Command-line commands exit with clear non-zero errors for missing project files and unknown identifiers
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run the command-line tool with missing-project-file
    And I run the command-line tool with unknown-setup-id
    And I run the command-line tool with unknown-operation-id
    And I run the command-line tool with unknown-tool-id
    And I run the command-line tool with unknown-machine-id
    And I run the command-line tool with unknown-post-id
    Then each invalid command-line invocation exits with a non-zero status and an actionable error message

  @ignore
  Scenario: Adding a custom fixture model and removing workholding fixtures through the command-line persists cleanly
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a custom fixture mesh file saved on disk
    When I add the custom fixture model to the setup through the command-line
    And I remove the workholding fixture from the setup through the command-line
    Then adding the custom fixture model registers it on the setup and removing it clears the fixture cleanly
