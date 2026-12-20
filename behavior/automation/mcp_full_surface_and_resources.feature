@automation
Feature: Full Local Automation Tool Surface, Resources, Prompts, Security, and Live Desktop Control
  As a CNC Machinist
  I want local automation tools, resource catalogs, guided machining prompts, read-only security boundaries, and live desktop viewport controls to operate predictably end to end
  So that automated workflows and assistants can inspect, configure, verify, and preview machining jobs safely

  Scenario: Automation project_new creates a pure-2D project file on disk
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I create a pure-2D project through local automation
    Then the created pure-2D automation project exists on disk

  Scenario: Automation project_save persists the active project cleanly
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I save the active project through local automation
    Then local automation confirms the project saved

  Scenario: Automation project_swap_machine swaps the active project machine to milo-1.5
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I swap the project machine to milo-1.5 through local automation
    Then local automation reports swapped target machine ID milo-1.5

  Scenario: Automation CAD inspection reports positive face counts and project model entries
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I inspect the project model through local automation
    Then local automation CAD inspection reports a positive face count
    And local automation reports a non-empty project model list

  Scenario: Automation entity measurement reports positive face counts
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I measure model entities through local automation
    Then local automation entity measurement reports a positive face count

  Scenario: Automation reach analysis reports cutter diameter for a project tool
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run reach analysis through local automation
    Then reach analysis reports a positive tool diameter

  Scenario: Automation sample catalog lists built-in sample projects
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I list built-in samples through local automation
    Then the sample catalog reports at least 1 built-in sample

  Scenario: Automation setup inspection reports a WCS frame for the primary setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I inspect the primary setup through local automation
    Then local automation setup inspection reports a WCS frame

  Scenario: Automation setup_manage duplicates an existing setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I duplicate the primary setup through local automation
    Then local automation setup listing contains 2 setups

  Scenario: Automation setup_manage renames an existing secondary setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a secondary setup exists in the project
    When I rename the secondary setup to Temp Setup 2 through local automation
    Then local automation setup listing shows setup name Temp Setup 2

  Scenario: Automation setup_manage removes an existing secondary setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a secondary setup exists in the project
    When I remove the secondary setup through local automation
    Then local automation setup listing contains 1 setup

  Scenario: Automation sketch tools create a rectangular sketch listed in sketch_list
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I create a rectangular sketch through local automation
    Then sketch listing includes the created sketch ID

  Scenario: Automation workholding_add places a vise fixture on the setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add a vise fixture through local automation
    Then local automation workholding listing includes the added vise fixture ID

  Scenario: Automation workholding_remove deletes an existing vise fixture from the setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a vise fixture exists on the primary setup
    When I remove the vise fixture through local automation
    Then local automation workholding listing contains 0 fixtures

  Scenario: Automation keepout_manage adds a shared keep-out region
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add a keep-out region through local automation
    Then local automation keep-out listing includes the added keep-out ID

  Scenario: Automation keepout_manage removes an existing shared keep-out region
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a shared keep-out region exists in the project
    When I remove the keep-out region through local automation
    Then local automation keep-out listing contains 0 keep-out regions

  Scenario: Automation catalog tools list built-in materials, machines, and post-processors
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I list shop catalogs through local automation
    Then local automation lists at least 13 materials
    And local automation lists built-in machines and post-processors

  Scenario: Automation tools_manage adds a cutter to the project tool library
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add a project tool through local automation
    Then local automation project tool listing includes the added tool ID

  Scenario: Automation tools_manage removes an existing spare cutter from the project tool library
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an unused spare cutter exists in the project tool library
    When I remove the spare project tool through local automation
    Then the spare project tool is absent from local automation tool listing

  Scenario: Automation op_add creates a facing operation visible to op_inspect
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I create a facing operation through local automation
    Then local automation operation inspection matches the created facing operation ID

  Scenario: Automation op_edit updates an existing facing operation name
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I edit the facing operation through local automation
    Then local automation operation inspection reflects the edited facing operation name

  Scenario: Automation op_manage removes an existing facing operation from the setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I remove the facing operation through local automation
    Then local automation operation listing contains 0 operations

  Scenario: Automation machinability advisor checks a setup with a facing operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run the machinability advisor check through local automation
    Then the machinability advisor returns a structured report
    And project validation reports zero-errors

  Scenario: Automation verify_gcode backplots a valid cutting program
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I verify a valid G-code program through local automation
    Then automation G-code verification reports passed true

  Scenario: Automation bundle_manage packs a portable project archive on disk
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I pack a portable project bundle through local automation
    Then the packed automation bundle archive exists on disk

  Scenario: Automation bundle_manage unpacks a portable project archive to disk
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a packed automation project bundle exists on disk
    When I unpack the portable project bundle through local automation
    Then the unpacked portable bundle writes a valid project manifest on disk

  Scenario: Automation resource catalog URIs return structured project, catalog, setup, and operation payloads
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I read the project-and-catalog automation resource
    And I read the setup-and-operation automation resource
    Then every automation resource returns structured project, catalog, setup, and operation data

  Scenario: Automation guided machining prompt templates resolve with caller parameters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I request the guided-machining-templates automation prompt
    Then every guided machining prompt template returns non-empty messages containing caller parameters

  Scenario: Read-only automation server refuses mutating tool calls with write-enable guidance
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And the local automation server is running in read-only mode
    When I attempt mutating tool calls against the read-only automation server
    Then mutating tool calls are refused with write-enable guidance
    And the read-only automation project manifest is unchanged

  Scenario: Read-only automation server rejects path-traversal and out-of-workspace file requests
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And the local automation server is running in read-only mode
    When I request path-traversal and out-of-workspace files through the automation server
    Then out-of-workspace file paths are refused
    And the read-only automation project manifest is unchanged

  Scenario: Standard-IO automation transport serves read-only initialization and project inspection
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And the local automation server is running in read-only mode
    When I send read-only inspection queries over the standard-IO automation transport
    Then standard-IO automation transport returns matching project names and catalog counts

  @gui
  Scenario: Live desktop automation focuses browser items, selects models, and frames setup parts
    Given a desktop session with an open machining project and the embedded local automation server enabled
    When I focus the browser item, select the target model, and frame the setup part through desktop automation
    Then the desktop workspace focuses the requested browser item, selects the target model, and frames the setup part

  @gui
  Scenario: Live desktop automation opens external G-code in standalone backplot mode without mutating the project
    Given a desktop session with an open machining project and the embedded local automation server enabled
    And an external G-code file containing a valid multi-pass cutting program
    When I open the external G-code in backplot mode through desktop automation
    Then the desktop workspace opens the external G-code program in standalone backplot mode with positive removed volume
