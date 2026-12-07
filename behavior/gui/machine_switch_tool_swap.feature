@gui @machines
Feature: Machine Switch Tool Swap
  As a CNC Machinist
  I want switching the target machine profile to propose compatible tool replacements and apply the swap atomically
  So that moving a job between CNC machines updates every operation safely and remains fully reversible with Undo

  Scenario: Switching the target CNC machine proposes compatible tool replacements and applies the swap atomically
    Given a project with operations using cutting tools from a source machine profile and a different target machine profile
    When I initiate a target machine switch to review proposed tool replacements
    And I confirm the proposed machine switch and tool replacements
    And I undo the machine switch tool swap
    Then compatible tool replacements are proposed for every affected cutting tool
    And the affected operations switch to the target machine tools and require regeneration
    And unused replaced cutting tools are pruned from the project
    And undoing the swap restores the prior machine profile and original operation tools
