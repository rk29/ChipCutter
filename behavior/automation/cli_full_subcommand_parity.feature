@automation
Feature: Full Command-Line Subcommand Parity for Projects, Setups, Operations, Tools, Workholding, and Verification
  As a CNC Machinist
  I want every command-line project, setup, operation, keep-out, tool library, fixture, sample generation, G-code verification, benchmarking, and measurement command to behave consistently and persist cleanly
  So that headless shop automation and scripted builds have full feature parity with interactive workflows

  Scenario: Full command-line project and setup management workflow swaps machines, manages models, and maintains setups cleanly
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run the command-line project and setup management commands
    And I save the project file to disk and reload it
    Then the command-line project and setup management workflow persists every machine swap, model change, and setup edit cleanly
    And reloading the saved project preserves the configured state identically

  Scenario: Full command-line operation and keep-out management workflow creates, edits, reorders, unsuppresses, and applies keep-outs cleanly
    Given a pocketed-plate 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    When I run the command-line operation and keep-out management commands
    And I validate the project
    Then the command-line operation and keep-out management workflow updates operations and keep-out regions accurately
    And project validation reports zero-errors

  Scenario: Full command-line tool library management workflow edits, duplicates, prunes, syncs tools, manages cutting presets, and refuses removing an in-use tool without force
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run the command-line tool library and preset management commands
    Then removing an in-use cutter is refused unless forced while tool edits, duplication, unused pruning, machine sync, preset management, and material listing succeed

  Scenario: Command-line custom fixture attachment, fixture removal, post-processor listing, and built-in sample part generation succeed cleanly
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I attach and remove a custom fixture model, list post-processors, and generate a sample part via the command-line
    Then the custom fixture model attaches and removes cleanly, available post-processors are listed, and the generated sample CAD part imports with valid bounds

  Scenario: Standalone command-line G-code verification exercises target comparison, tool libraries, inch fallback, arc center mode, strict failure exit, report output, and stock mesh export
    Given an external G-code file containing a valid multi-pass cutting program
    And an external G-code file containing a rapid traverse plunging into uncut stock
    And an external G-code file containing an inch-units cutting program without a unit modal code
    And an external G-code file containing an absolute arc-center cutting program
    And an external G-code file containing a cutting program referencing an undefined tool number
    When I verify the declared G-code programs with command-line report, mesh export, unit fallback, arc mode, and strict flags
    Then standalone command-line G-code verification writes the structured report and exported stock mesh for valid programs
    And standalone command-line G-code verification exits with failure under strict mode when critical crashes are detected

  Scenario: Command-line validation with generation, simulation benchmarking with stock mesh export, and entity-to-entity measurement commands succeed cleanly
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    And a 3-axis setup with exact-model-box stock
    And a facing operation with a flat-endmill cutter
    When I run command-line validation with generation, simulation benchmarking with mesh export, and bore entity measurement
    Then project validation reports zero-errors
    And command-line simulation benchmarking exports a valid stock mesh while entity measurement reports accurate dimensions
