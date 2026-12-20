@automation
Feature: Full Local Automation Tool Surface, Resources, Prompts, Security, and Live Desktop Control
  As a CNC Machinist
  I want local automation tools, resource catalogs, guided machining prompts, read-only security boundaries, and live desktop viewport controls to operate predictably end to end
  So that automated workflows and assistants can inspect, configure, verify, and preview machining jobs safely

  Scenario: Automation project lifecycle tools inspect, create, open, save, and swap machines
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I exercise project lifecycle and machine swap automation tools
    Then project lifecycle tools confirm saved state and swapped target machine ID milo-1.5

  Scenario: Automation CAD inspection and measurement tools report model faces and entities
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run CAD inspection and entity measurement automation tools
    Then CAD inspection and measurement report positive face counts and a non-empty model list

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

  Scenario: Automation setup tools list, inspect, duplicate, rename, and remove setups
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run setup list, inspect, and lifecycle automation tools
    Then setup inspection reports a WCS frame and the duplicated setup is renamed and removed

  Scenario: Automation sketch tools create, author geometry in, and list sketches
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I create and list a rectangular sketch through local automation
    Then sketch listing includes the created sketch ID

  Scenario: Automation workholding tools add, list, and remove a vise fixture
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add, list, and remove a vise fixture through local automation
    Then the vise fixture ID is listed after adding and matches the removed fixture ID

  Scenario: Automation keep-out tools add, list, and remove a keep-out region
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I add, list, and remove a keep-out region through local automation
    Then the keep-out region ID appears in listings and is removed on request

  Scenario: Automation catalog and tool library tools list shop catalogs and manage project cutters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I list shop catalogs and add and remove a project tool through local automation
    Then shop catalogs list at least 13 materials, built-in machines and posts, and the temporary tool adds and removes

  Scenario: Automation operation tools create, edit, and remove a facing operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I create, edit, and remove a facing operation through local automation
    Then the facing operation ID matches inspection and lifecycle edits persist

  Scenario: Automation machinability advisor checks a setup with a facing operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run the machinability advisor check through local automation
    Then the machinability advisor returns a structured report and project validation reports zero-errors

  Scenario: Automation verify_gcode backplots a valid cutting program
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I verify a valid G-code program through local automation
    Then automation G-code verification reports passed true

  Scenario: Automation bundle_manage packs and unpacks a portable project archive
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I pack and unpack a portable project bundle through local automation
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
    Then mutating tool calls are refused with write-enable guidance and the project manifest is unchanged

  Scenario: Read-only automation server rejects path-traversal and out-of-workspace file requests
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And the local automation server is running in read-only mode
    When I request path-traversal and out-of-workspace files through the automation server
    Then out-of-workspace file paths are refused and the project manifest is unchanged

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
