@automation
Feature: Full Local Automation Tool Surface, Resources, Prompts, Security, and Live Desktop Control
  As a CNC Machinist
  I want local automation tools, resource catalogs, guided machining prompts, read-only security boundaries, and live desktop viewport controls to work reliably end to end
  So that automated workflows and assistants can inspect, configure, verify, and preview machining jobs safely

  Scenario: Core automation project, CAD inspection, measurement, reach, and sample catalog tools succeed cleanly
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I exercise project lifecycle, CAD inspection, measurement, reach analysis, and sample catalog automation tools
    Then the project, CAD inspection, measurement, reach analysis, and sample catalog automation tools succeed and preserve valid project state

  Scenario: Core automation setup, sketch, workholding, and keep-out tools manage machining job structure cleanly
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I exercise setup, sketch, workholding, and keep-out automation tools
    Then the setup, sketch, workholding, and keep-out automation tools succeed and preserve valid project state

  Scenario: Core automation tool library, operation, advisor, backplot, bundle, and validation tools succeed cleanly
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I exercise catalog, tool library, operation, advisor, backplot, bundle, and validation automation tools
    Then the catalog, tool library, operation, advisor, backplot, bundle, and validation automation tools succeed cleanly
    And project validation reports zero-errors

  Scenario: Automation resource catalog and guided machining prompt templates are discoverable and readable
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I read the project-and-catalog automation resource
    And I read the setup-and-operation automation resource
    And I request the guided-machining-templates automation prompt
    Then every automation resource returns structured project, catalog, setup, and operation data
    And every guided machining prompt template resolves cleanly with actionable parameters

  Scenario: Default read-only automation server rejects mutating calls, enforces workspace boundaries, and serves standard-IO read-only queries
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And the local automation server is running in read-only mode
    When I attempt a mutating tool call and an out-of-workspace path request against the read-only automation server
    And I send read-only inspection queries over the standard-IO automation transport
    Then the read-only automation server refuses mutating tool calls and out-of-workspace paths without modifying the project
    And standard-IO automation transport returns consistent read-only project inspection results

  @gui
  Scenario: Live desktop automation focuses browser items, selects models, focuses setup parts, and opens external G-code in backplot mode
    Given a desktop session with an open machining project and the embedded local automation server enabled
    And an external G-code file containing a valid multi-pass cutting program
    When I focus the browser item, select the target model, frame the setup part, and open the external G-code in backplot mode through the live desktop automation server
    Then the desktop workspace focuses the requested browser item, selects the target model, and frames the setup part
    And the desktop workspace opens the external G-code program in standalone backplot mode
