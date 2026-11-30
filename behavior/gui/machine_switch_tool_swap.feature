@gui @machines
Feature: Machine Switch Tool Swap
  As a CNC Machinist
  I want switching the target machine profile to propose compatible tool replacements and apply the swap atomically
  So that moving a job between CNC machines updates every operation safely and remains fully reversible with Undo

  Scenario: Switching the target CNC machine proposes compatible tool replacements and applies the swap atomically
    Given a project with operations using cutting tools from a source machine profile and a different target machine profile
    When I switch the target machine through the machine switch tool swap workflow and confirm the proposed replacements
    Then compatible replacements are proposed, affected operations switch to the target machine tools and need regeneration, unused replaced tools are pruned, and Undo restores the prior machine and tools
