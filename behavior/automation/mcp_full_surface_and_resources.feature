@automation
Feature: Full Local Automation Tool Surface, Resources, Prompts, Security, and Live Desktop Control
  As a CNC Machinist
  I want local automation tools, resource catalogs, guided machining prompts, read-only security boundaries, and live desktop viewport controls to work reliably end to end
  So that automated workflows and assistants can inspect, configure, verify, and preview machining jobs safely

  @ignore
  Scenario: Core automation tool workflows manage projects, machines, samples, setups, sketches, workholding, keep-outs, tools, advisor, backplot, and bundles
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I invoke the project-cad-reach automation tool workflow
    And I invoke the setups-workholding-keepouts automation tool workflow
    And I invoke the tools-ops-advisor-backplot automation tool workflow
    Then every core automation tool workflow succeeds and preserves valid project state
    And project validation reports zero-errors

  @ignore
  Scenario: Automation resource catalog and guided machining prompt templates are discoverable and readable
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I read the project-and-catalog automation resource
    And I read the setup-and-operation automation resource
    And I request the guided-machining-templates automation prompt
    Then every automation resource returns structured project, catalog, setup, and operation data
    And every guided machining prompt template resolves cleanly with actionable parameters

  @ignore
  Scenario: Default read-only automation server rejects mutating calls, enforces workspace boundaries, and serves standard-IO read-only queries
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And the local automation server is running in read-only mode
    When I attempt a mutating tool call and an out-of-workspace path request against the read-only automation server
    And I send read-only inspection queries over the standard-IO automation transport
    Then the read-only automation server refuses mutating tool calls and out-of-workspace paths without modifying the project
    And standard-IO automation transport returns consistent read-only project inspection results

  @ignore @gui
  Scenario: Live desktop automation focuses browser items, selects models, focuses setup parts, and opens external G-code in backplot mode
    Given a desktop session with an open machining project and the embedded local automation server enabled
    And an external G-code file containing a valid multi-pass cutting program
    When I invoke the gui-focus-and-backplot automation tool workflow
    Then the desktop workspace focuses the requested browser item, selects the target model, and frames the setup part
    And the desktop workspace opens the external G-code program in standalone backplot mode
